//! Finds and downloads new builds. Every build from the main branch is a GitHub release
//! `build-<n>`; the same scheme as in Musiton, from whose updater this is adapted.

use std::ffi::OsString;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use sha2::{Digest, Sha256};

/// The page where people download Soundify by hand.
pub const RELEASES_PAGE: &str = "https://github.com/spoerkfabian-oss/Soundify/releases/latest";

const LATEST: &str = "https://api.github.com/repos/spoerkfabian-oss/Soundify/releases/latest";
/// The Windows installer puts this next to the program.
const UNINSTALLER: &str = "uninstall.exe";
/// Where the Linux packages put the program.
const LINUX_PROGRAM: &str = "/usr/bin/soundify";
/// Shows the system's password window and runs a command as administrator.
const PKEXEC: &str = "/usr/bin/pkexec";

/// A connection that stays silent for this long is given up.
const TIMEOUT: Duration = Duration::from_secs(20);

/// Packages are about 25 MB. Anything far above is none, and must not fill the disk.
const MAX_SETUP: u64 = 400_000_000;

/// Installers of this age are left over from earlier updates.
const OLD: Duration = Duration::from_secs(24 * 60 * 60);

/// How Soundify was installed on Linux.
#[derive(Debug, PartialEq)]
struct LinuxPackage {
    /// The file of a release that installs it.
    setup: &'static str,
    /// Exists while the package is installed.
    trace: &'static str,
    /// Installs a file with all it needs, without questions.
    installer: [&'static str; 3],
}

const LINUX_PACKAGES: [LinuxPackage; 2] = [
    LinuxPackage {
        setup: "Soundify-amd64.deb",
        trace: "/var/lib/dpkg/info/soundify.list",
        installer: ["/usr/bin/apt-get", "install", "--yes"],
    },
    LinuxPackage {
        setup: "Soundify-x86_64.rpm",
        trace: "/usr/share/soundify/package",
        installer: ["/usr/bin/dnf", "install", "--assumeyes"],
    },
];

/// The installed package. `exists` tells whether there is a file.
fn linux_package(exists: impl Fn(&str) -> bool) -> Option<&'static LinuxPackage> {
    LINUX_PACKAGES
        .iter()
        .find(|p| exists(p.trace) && exists(p.installer[0]))
}

fn installed_package() -> Option<&'static LinuxPackage> {
    linux_package(|file| Path::new(file).exists())
}

/// The file of a release that installs Soundify on this system.
fn setup_name() -> &'static str {
    if cfg!(windows) {
        "Soundify-setup.exe"
    } else {
        installed_package().unwrap_or(&LINUX_PACKAGES[0]).setup
    }
}

/// Why an update did not work.
#[derive(Debug, thiserror::Error)]
pub enum UpdateError {
    /// No usable connection.
    #[error("no connection to GitHub ({0}); check the internet connection")]
    Network(#[from] ureq::Error),
    /// Private repository or nothing published yet.
    #[error("no published version was found on GitHub")]
    NothingPublished,
    /// Any other answer than "here it is".
    #[error("GitHub answered with error {0}; please try again later")]
    Status(u16),
    /// The answer has an unknown form, or files are missing.
    #[error("the newest version on GitHub is incomplete; please try again later")]
    Incomplete,
    /// Wrong checksum.
    #[error("the download is damaged; please try again")]
    Damaged,
    /// The user cancelled.
    #[error("cancelled")]
    Cancelled,
    /// Disk full, no permission, ...
    #[error("the update could not be saved: {0}")]
    File(#[from] std::io::Error),
    /// The password window was closed or the password was wrong.
    #[error("the password was not entered, so nothing was changed")]
    NoPermission,
    /// Installed, but the new version did not start.
    #[error("the update is installed, but Soundify could not start again")]
    NotRestarted,
    /// The system's package manager failed.
    #[error(
        "the system could not install the package; close other software installers and try again"
    )]
    Install,
}

/// The newest published build.
#[derive(Debug, Clone, PartialEq)]
pub struct Release {
    /// Build number.
    pub build: u64,
    /// What changed.
    pub notes: String,
    setup: Setup,
}

/// The installer or package of a release.
#[derive(Debug, Clone, PartialEq)]
struct Setup {
    url: String,
    /// Checksum published by GitHub, in lower-case hex.
    sha256: String,
}

/// Progress of a download, shared between threads.
#[derive(Debug, Default)]
pub struct Progress {
    done: AtomicU64,
    total: AtomicU64,
    cancelled: AtomicBool,
}

impl Progress {
    /// Downloaded and total bytes; the total is 0 while unknown.
    pub fn bytes(&self) -> (u64, u64) {
        (
            self.done.load(Ordering::Relaxed),
            self.total.load(Ordering::Relaxed),
        )
    }

    /// Stops the download.
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }
}

/// Can this `program` update itself? Only a copy from the Windows installer or a Linux
/// package can.
pub fn can_install(program: &Path) -> bool {
    if cfg!(windows) {
        program
            .parent()
            .is_some_and(|folder| folder.join(UNINSTALLER).exists())
    } else {
        cfg!(target_os = "linux")
            && program == Path::new(LINUX_PROGRAM)
            && installed_package().is_some()
            && Path::new(PKEXEC).exists()
    }
}

/// Where downloads go. On Linux only below the user's own folder: others could prepare one in the
/// common folder for temporary files and exchange the package before the system installs it.
/// On Windows that folder belongs to the user.
fn download_folder(variable: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    let folder = |name| {
        variable(name)
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
    };
    let cache = if cfg!(windows) {
        Some(std::env::temp_dir())
    } else {
        folder("XDG_CACHE_HOME").or_else(|| folder("HOME").map(|home| home.join(".cache")))
    };
    Some(cache?.join("soundify-update"))
}

pub(crate) fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .http_status_as_error(false)
        .https_only(true)
        .timeout_resolve(Some(TIMEOUT))
        .timeout_connect(Some(TIMEOUT))
        .timeout_recv_response(Some(TIMEOUT))
        .timeout_per_read(Some(TIMEOUT))
        .user_agent("Soundify")
        .build()
        .into()
}

/// Asks GitHub for the newest build. Blocks: call it on a thread of its own.
pub fn newest() -> Result<Release, UpdateError> {
    let mut response = agent()
        .get(LATEST)
        .header("Accept", "application/vnd.github+json")
        .call()?;
    match response.status().as_u16() {
        200 => parse(&response.body_mut().read_to_string()?, setup_name())
            .ok_or(UpdateError::Incomplete),
        404 => Err(UpdateError::NothingPublished),
        status => Err(UpdateError::Status(status)),
    }
}

/// Reads GitHub's description of a release. A release whose installer (the file `name`) or
/// checksum is missing is refused.
fn parse(json: &str, name: &str) -> Option<Release> {
    let release: serde_json::Value = serde_json::from_str(json).ok()?;
    let tag = release["tag_name"].as_str()?;
    let setup = release["assets"]
        .as_array()?
        .iter()
        .find(|a| a["name"] == name)?;
    Some(Release {
        build: tag.strip_prefix("build-")?.parse().ok()?,
        notes: release["body"].as_str().unwrap_or_default().trim().into(),
        setup: Setup {
            url: setup["browser_download_url"].as_str()?.into(),
            sha256: setup["digest"]
                .as_str()?
                .strip_prefix("sha256:")?
                .to_ascii_lowercase(),
        },
    })
}

/// Removes the installers of earlier updates. Younger ones stay: another Soundify, or a
/// download that was just cancelled, may still be writing.
fn remove_old(folder: &Path, age: Duration) {
    // Nothing is removed through a link to another folder.
    if !std::fs::symlink_metadata(folder).is_ok_and(|m| m.is_dir()) {
        return;
    }
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let changed = entry.metadata().and_then(|m| m.modified()).ok();
        let old = changed.and_then(|c| c.elapsed().ok());
        if old.is_some_and(|old| old >= age) {
            // Best effort: one may still be in use.
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// Downloads and checks the installer. Blocks: call it on a thread of its own.
pub fn download(release: &Release, progress: &Arc<Progress>) -> Result<PathBuf, UpdateError> {
    let folder = download_folder(|name| std::env::var_os(name));
    let folder = folder.ok_or_else(|| std::io::Error::other("there is no folder for it"))?;
    std::fs::create_dir_all(&folder)?;
    remove_old(&folder, OLD);
    let mut response = agent().get(&release.setup.url).call()?;
    let status = response.status().as_u16();
    if status != 200 {
        return Err(UpdateError::Status(status));
    }
    let length = response.body().content_length().unwrap_or(0);
    if length > MAX_SETUP {
        return Err(UpdateError::Damaged);
    }
    progress.total.store(length, Ordering::Relaxed);
    // A name of its own: a cancelled download may still be about to end on its thread.
    static COUNT: AtomicU64 = AtomicU64::new(0);
    let n = COUNT.fetch_add(1, Ordering::Relaxed);
    let file = folder.join(format!("{}-{n}-{}", std::process::id(), setup_name()));
    let body = response.body_mut().with_config().limit(u64::MAX).reader();
    let result = save(body, &file, &release.setup.sha256, MAX_SETUP, progress);
    if result.is_err() {
        // Best effort: the next try overwrites the file anyway.
        let _ = std::fs::remove_file(&file);
    }
    result.map(|()| file)
}

/// Writes `source`, at most `most` bytes, to `file` and compares the checksum.
fn save(
    mut source: impl Read,
    file: &Path,
    sha256: &str,
    most: u64,
    progress: &Progress,
) -> Result<(), UpdateError> {
    let mut written = 0;
    let mut out = std::fs::File::create(file)?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0; 1 << 16];
    loop {
        if progress.cancelled.load(Ordering::Relaxed) {
            return Err(UpdateError::Cancelled);
        }
        let n = source.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        written += n as u64;
        if written > most {
            return Err(UpdateError::Damaged);
        }
        out.write_all(&buffer[..n])?;
        hasher.update(&buffer[..n]);
        progress.done.fetch_add(n as u64, Ordering::Relaxed);
    }
    out.sync_all()?;
    let sum: String = hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    if sum == sha256 {
        Ok(())
    } else {
        Err(UpdateError::Damaged)
    }
}

/// Installs a downloaded update. Soundify must close when this succeeds; the new version
/// starts by itself. Blocks: call it on a thread of its own.
pub fn install(setup: &Path) -> Result<(), UpdateError> {
    if cfg!(windows) {
        // Without questions (`/P`); starts Soundify again when done (`/R`). It waits for this
        // program to close, or ends it.
        Command::new(setup).args(["/P", "/R"]).spawn()?;
        return Ok(());
    }
    let package = installed_package().ok_or(UpdateError::Install)?;
    // Asks for the password in a window of the system.
    let status = Command::new(PKEXEC)
        .args(package.installer)
        .arg(setup)
        .status()?;
    judge_install(status.code())?;
    match Command::new(LINUX_PROGRAM).spawn() {
        Ok(_) => Ok(()),
        Err(_) => Err(UpdateError::NotRestarted),
    }
}

/// What the exit code of `pkexec` with a package manager means.
fn judge_install(code: Option<i32>) -> Result<(), UpdateError> {
    match code {
        Some(0) => Ok(()),
        // Window closed, not allowed.
        Some(126 | 127) => Err(UpdateError::NoPermission),
        _ => Err(UpdateError::Install),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ANSWER: &str = r#"{
        "tag_name": "build-42",
        "body": "feat: something\n",
        "assets": [
            {"name": "Soundify-linux-x86_64.tar.gz", "browser_download_url": "https://x/l"},
            {"name": "SETUP", "browser_download_url": "https://x/s",
             "digest": "sha256:ABCDEF"}
        ]
    }"#;

    #[test]
    fn a_release_is_read_from_the_answer() {
        let r = parse(ANSWER, "SETUP").unwrap();
        assert_eq!((r.build, r.notes.as_str()), (42, "feat: something"));
        assert_eq!(r.setup.url, "https://x/s");
        assert_eq!(r.setup.sha256, "abcdef");
    }

    #[test]
    fn unusable_releases_are_refused() {
        assert_eq!(parse("not json", "SETUP"), None);
        assert_eq!(parse(&ANSWER.replace("build-42", "v1.0"), "SETUP"), None);
        assert_eq!(parse(ANSWER, "Soundify-setup.exe"), None);
        assert_eq!(parse(&ANSWER.replace("digest", "other"), "SETUP"), None);
    }

    #[cfg(unix)]
    #[test]
    fn downloads_never_go_where_others_can_exchange_them() {
        let place = |set: &[(&str, &str)]| {
            let value = |name: &str| set.iter().find(|(n, _)| *n == name).map(|(_, v)| v.into());
            download_folder(value)
        };
        let usual = Some(PathBuf::from("/home/me/.cache/soundify-update"));
        assert_eq!(place(&[("HOME", "/home/me")]), usual);
        assert_eq!(
            place(&[("HOME", "/home/me"), ("XDG_CACHE_HOME", "x")]),
            usual
        );
        assert_eq!(place(&[]), None);
        assert_eq!(place(&[("HOME", "")]), None);
    }

    #[test]
    fn a_copy_that_was_not_installed_cannot_update_itself() {
        assert!(!can_install(Path::new("/home/me/soundify")));
        assert!(!can_install(Path::new("")));
    }

    #[test]
    fn every_linux_package_gets_its_own_file() {
        let setup = |files: &[&str]| linux_package(|f| files.contains(&f)).map(|p| p.setup);
        let (deb, rpm) = (
            "/var/lib/dpkg/info/soundify.list",
            "/usr/share/soundify/package",
        );
        let (apt, dnf) = ("/usr/bin/apt-get", "/usr/bin/dnf");
        assert_eq!(setup(&[deb, apt]), Some("Soundify-amd64.deb"));
        assert_eq!(setup(&[rpm, dnf]), Some("Soundify-x86_64.rpm"));
        // Some have the other package manager as well.
        assert_eq!(setup(&[rpm, apt, dnf]), Some("Soundify-x86_64.rpm"));
        assert_eq!(setup(&[rpm]), None);
        assert_eq!(setup(&[apt, dnf]), None);
    }

    #[test]
    fn a_closed_password_window_is_not_a_success() {
        assert!(judge_install(Some(0)).is_ok());
        assert!(matches!(
            judge_install(Some(126)),
            Err(UpdateError::NoPermission)
        ));
        assert!(matches!(
            judge_install(Some(100)),
            Err(UpdateError::Install)
        ));
        assert!(matches!(judge_install(None), Err(UpdateError::Install)));
    }

    /// SHA-256 of "abc".
    const ABC: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

    fn save_abc(name: &str, sha256: &str, progress: &Progress) -> Result<Vec<u8>, UpdateError> {
        let file = std::env::temp_dir().join(format!("soundify-{name}-{}", std::process::id()));
        let result = save(&b"abc"[..], &file, sha256, 3, progress);
        let content = std::fs::read(&file)?;
        std::fs::remove_file(&file)?;
        result.map(|()| content)
    }

    #[test]
    fn only_a_download_with_the_right_checksum_is_accepted() {
        let progress = Progress::default();
        assert_eq!(save_abc("good", ABC, &progress).unwrap(), b"abc");
        assert_eq!(progress.bytes().0, 3);
        let wrong = save_abc("bad", "00", &Progress::default());
        assert!(matches!(wrong, Err(UpdateError::Damaged)));
    }

    #[test]
    fn a_download_that_does_not_end_is_stopped() {
        let file = std::env::temp_dir().join(format!("soundify-endless-{}", std::process::id()));
        let progress = Progress::default();
        let result = save(std::io::repeat(1), &file, ABC, 100_000, &progress);
        let written = std::fs::metadata(&file).unwrap().len();
        std::fs::remove_file(&file).unwrap();
        assert!(matches!(result, Err(UpdateError::Damaged)));
        assert!(written <= 100_000);
    }

    #[test]
    fn a_new_download_leaves_the_one_before_alone() {
        let folder = std::env::temp_dir().join(format!("soundify-old-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let (young, old) = (folder.join("young"), folder.join("old"));
        std::fs::write(&young, "").unwrap();
        let file = std::fs::File::create(&old).unwrap();
        let yesterday = std::time::SystemTime::now() - OLD * 2;
        file.set_modified(yesterday).unwrap();
        drop(file);
        remove_old(&folder, OLD);
        assert!(young.exists() && !old.exists());
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_download_can_be_cancelled() {
        let progress = Progress::default();
        progress.cancel();
        let result = save_abc("cancel", ABC, &progress);
        assert!(matches!(result, Err(UpdateError::Cancelled)));
    }
}
