//! Finds and downloads new builds. Every build from the main branch is a GitHub release
//! `build-<n>`; the same scheme as in Musiton, from whose updater this is adapted.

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
/// The file of a release that installs Soundify on this system.
const SETUP: &str = if cfg!(windows) {
    "Soundify-setup.exe"
} else {
    "Soundify-amd64.deb"
};
/// The Windows installer puts this next to the program.
const UNINSTALLER: &str = "uninstall.exe";
/// Where the Linux package puts the program.
const LINUX_PROGRAM: &str = "/usr/bin/soundify";
/// Exists while the Linux package is installed.
const LINUX_PACKAGE: &str = "/var/lib/dpkg/info/soundify.list";
/// Shows the system's password window and runs a command as administrator.
const PKEXEC: &str = "/usr/bin/pkexec";

/// A connection that stays silent for this long is given up.
const TIMEOUT: Duration = Duration::from_secs(20);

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

/// Can this `program` update itself? Only a copy from the Windows installer or the Linux
/// package can.
pub fn can_install(program: &Path) -> bool {
    if cfg!(windows) {
        program
            .parent()
            .is_some_and(|folder| folder.join(UNINSTALLER).exists())
    } else {
        cfg!(target_os = "linux")
            && program == Path::new(LINUX_PROGRAM)
            && Path::new(LINUX_PACKAGE).exists()
            && Path::new(PKEXEC).exists()
    }
}

/// Folder for downloads. On Linux the temporary folder is shared by all users, and another
/// one could swap the package before it is installed as administrator; so it is the user's
/// own cache there.
fn download_folder() -> PathBuf {
    let cache = if cfg!(windows) {
        None
    } else {
        std::env::var_os("XDG_CACHE_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| std::env::var_os("HOME").map(|home| Path::new(&home).join(".cache")))
    };
    cache
        .unwrap_or_else(std::env::temp_dir)
        .join("soundify-update")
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
        200 => parse(&response.body_mut().read_to_string()?).ok_or(UpdateError::Incomplete),
        404 => Err(UpdateError::NothingPublished),
        status => Err(UpdateError::Status(status)),
    }
}

/// Reads GitHub's description of a release. A release whose installer or checksum is
/// missing is refused.
fn parse(json: &str) -> Option<Release> {
    let release: serde_json::Value = serde_json::from_str(json).ok()?;
    let tag = release["tag_name"].as_str()?;
    let setup = release["assets"]
        .as_array()?
        .iter()
        .find(|a| a["name"] == SETUP)?;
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

/// Downloads and checks the installer. Blocks: call it on a thread of its own.
pub fn download(release: &Release, progress: &Arc<Progress>) -> Result<PathBuf, UpdateError> {
    let folder = download_folder();
    // Installers of earlier updates. Best effort: one may still be in use.
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder)?;
    let mut response = agent().get(&release.setup.url).call()?;
    let status = response.status().as_u16();
    if status != 200 {
        return Err(UpdateError::Status(status));
    }
    let length = response.body().content_length().unwrap_or(0);
    progress.total.store(length, Ordering::Relaxed);
    // A name of its own: a cancelled download may still be about to end on its thread.
    static COUNT: AtomicU64 = AtomicU64::new(0);
    let n = COUNT.fetch_add(1, Ordering::Relaxed);
    let file = folder.join(format!("{}-{n}-{SETUP}", std::process::id()));
    let body = response.body_mut().with_config().limit(u64::MAX).reader();
    let result = save(body, &file, &release.setup.sha256, progress);
    if result.is_err() {
        // Best effort: the next try overwrites the file anyway.
        let _ = std::fs::remove_file(&file);
    }
    result.map(|()| file)
}

/// Writes `source` to `file` and compares the checksum.
fn save(
    mut source: impl Read,
    file: &Path,
    sha256: &str,
    progress: &Progress,
) -> Result<(), UpdateError> {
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
    // Asks for the password in a window of the system.
    let status = Command::new(PKEXEC)
        .args(["/usr/bin/apt-get", "install", "--yes"])
        .arg(setup)
        .status()?;
    judge_install(status.code())?;
    match Command::new(LINUX_PROGRAM).spawn() {
        Ok(_) => Ok(()),
        Err(_) => Err(UpdateError::NotRestarted),
    }
}

/// What the exit code of `pkexec apt-get` means.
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

    /// The answer with the file for this system.
    fn answer() -> String {
        ANSWER.replace("SETUP", SETUP)
    }

    #[test]
    fn a_release_is_read_from_the_answer() {
        let r = parse(&answer()).unwrap();
        assert_eq!((r.build, r.notes.as_str()), (42, "feat: something"));
        assert_eq!(r.setup.url, "https://x/s");
        assert_eq!(r.setup.sha256, "abcdef");
    }

    #[test]
    fn unusable_releases_are_refused() {
        assert_eq!(parse("not json"), None);
        assert_eq!(parse(&answer().replace("build-42", "v1.0")), None);
        assert_eq!(parse(ANSWER), None);
        assert_eq!(parse(&answer().replace("digest", "other")), None);
    }

    #[test]
    fn a_copy_that_was_not_installed_cannot_update_itself() {
        assert!(!can_install(Path::new("/home/me/soundify")));
        assert!(!can_install(Path::new("")));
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
        let result = save(&b"abc"[..], &file, sha256, progress);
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
    fn a_download_can_be_cancelled() {
        let progress = Progress::default();
        progress.cancel();
        let result = save_abc("cancel", ABC, &progress);
        assert!(matches!(result, Err(UpdateError::Cancelled)));
    }
}
