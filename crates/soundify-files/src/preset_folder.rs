//! Presets of the user as files: one folder for each category.

use std::collections::BTreeSet;
use std::fs::{File, TryLockError};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use crate::dialog::file_name;
use crate::folder::settings_folder;
use crate::limited::read_within;

/// Ending of the files.
const ENDING: &str = "soundify";
/// Larger ones are no presets: 30 seconds in stereo take 7.5 MB, and there are three.
const MAX_FILE: u64 = 200_000_000;
/// More are not listed.
const MAX_LISTED: usize = 20_000;

/// A preset file.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct PresetFile {
    /// Name of its folder.
    pub category: String,
    /// Its name without the ending.
    pub name: String,
    /// Where it is.
    pub path: PathBuf,
}

/// The place for the user's presets.
#[derive(Debug, Clone)]
pub struct PresetFolder(PathBuf);

impl PresetFolder {
    /// The usual place. None without a home folder.
    pub fn usual() -> Option<Self> {
        settings_folder().map(Self)
    }

    /// Any other folder.
    pub fn at(folder: &Path) -> Self {
        Self(folder.to_owned())
    }

    /// Where the presets are, one folder for each category. It may not exist yet.
    pub fn presets(&self) -> PathBuf {
        self.0.join("presets")
    }

    /// All presets by category and name.
    pub fn list(&self) -> Vec<PresetFile> {
        let entries = |folder: &Path| std::fs::read_dir(folder).into_iter().flatten().flatten();
        let mut all: Vec<_> = entries(&self.presets())
            .flat_map(|folder| {
                let category = folder.file_name().to_string_lossy().into_owned();
                entries(&folder.path())
                    .map(move |file| (category.clone(), file.path()))
                    .collect::<Vec<_>>()
            })
            .filter(|(_, path)| path.extension().is_some_and(|e| e == ENDING))
            .filter_map(|(category, path)| {
                let name = path.file_stem()?.to_string_lossy().into_owned();
                Some(PresetFile {
                    category,
                    name,
                    path,
                })
            })
            .take(MAX_LISTED)
            .collect();
        all.sort();
        all
    }

    /// Where a preset with this name would be.
    pub fn place(&self, category: &str, name: &str) -> PresetFile {
        let (category, name) = (file_name(category), file_name(name));
        let folder = self.presets().join(&category);
        // Not `with_extension`: names can contain dots.
        let path = folder.join(format!("{name}.{ENDING}"));
        PresetFile {
            category,
            name,
            path,
        }
    }

    /// Names of the favourites. An error if there are some that cannot be read.
    pub fn favourites(&self) -> io::Result<BTreeSet<String>> {
        let text = match read_text(&self.0.join("favourites.txt")) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => String::new(),
            text => text?,
        };
        let names = text.lines().filter(|l| !l.is_empty());
        Ok(names.map(str::to_owned).collect())
    }

    /// Adds a favourite, or takes it away. Reads the file again before: app and plugin may
    /// both be open. Returns all of them.
    pub fn toggle_favourite(&self, name: &str) -> io::Result<BTreeSet<String>> {
        // Nobody else may read and write in between, or one of the two changes is lost.
        std::fs::create_dir_all(&self.0)?;
        // Held until the end of this function.
        let _lock = lock(&self.0.join("favourites.lock"))?;
        let mut all = self.favourites()?;
        if !all.remove(name) {
            all.insert(name.to_owned());
        }
        self.save_favourites(&all)?;
        Ok(all)
    }

    fn save_favourites(&self, all: &BTreeSet<String>) -> io::Result<()> {
        let text: String = all.iter().map(|name| format!("{name}\n")).collect();
        write_whole(&self.0.join("favourites.txt"), &text)
    }

    /// How far random sounds go, 0 to 1, as it was chosen last. App and plugin share it.
    pub fn wildness(&self) -> Option<f32> {
        let text = read_text(&self.wildness_file()).ok()?;
        let percent: u8 = text.trim().parse().ok()?;
        (percent <= 100).then(|| f32::from(percent) / 100.0)
    }

    /// Remembers it.
    pub fn keep_wildness(&self, wildness: f32) -> io::Result<()> {
        let percent = (wildness.clamp(0.0, 1.0) * 100.0).round();
        write_whole(&self.wildness_file(), &format!("{percent}\n"))
    }

    fn wildness_file(&self) -> PathBuf {
        self.0.join("random_wildness.txt")
    }

    /// The file for the last sound of the app.
    pub fn last_sound(&self) -> PathBuf {
        self.0.join(format!("last-sound.{ENDING}"))
    }
}

/// Reads a preset file.
pub fn read_preset(path: &Path) -> io::Result<String> {
    let bytes = read_within(path, MAX_FILE)?;
    let bytes = bytes.ok_or_else(|| io::Error::other("the file is too large"))?;
    String::from_utf8(bytes).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
}

/// Reads one of the small files. Never waits, unlike `read_to_string` at a pipe: the window
/// would stand still.
fn read_text(path: &Path) -> io::Result<String> {
    /// Far more than all favourites of a full folder.
    const LARGEST: u64 = 10_000_000;
    let bytes = read_within(path, LARGEST)?;
    let bytes = bytes.ok_or_else(|| io::Error::other("the file is too large"))?;
    String::from_utf8(bytes).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
}

/// Locks the file until the result is dropped. Waits a moment for other programs; one that
/// hangs must not stop this window for good. None where the system cannot lock files: a change
/// that is lost once is better than no favourites.
fn lock(path: &Path) -> io::Result<Option<File>> {
    const PATIENCE: Duration = Duration::from_secs(2);
    // Opening a pipe would wait for somebody who reads.
    if std::fs::metadata(path).is_ok_and(|about| !about.is_file()) {
        return Ok(None);
    }
    let mut options = File::options();
    let options = options.create(true).truncate(false).write(true);
    let Ok(file) = options.open(path) else {
        return Ok(None);
    };
    let start = Instant::now();
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(Some(file)),
            Err(TryLockError::Error(_)) => return Ok(None),
            Err(TryLockError::WouldBlock) if start.elapsed() >= PATIENCE => {
                return Err(io::Error::other("another program is busy with them"));
            }
            Err(TryLockError::WouldBlock) => std::thread::sleep(Duration::from_millis(2)),
        }
    }
}

/// Writes a file so that it is either complete or as before, whatever happens.
pub fn write_whole(path: &Path, text: &str) -> io::Result<()> {
    let folder = path.parent().unwrap_or(Path::new(""));
    std::fs::create_dir_all(folder)?;
    let (unfinished, mut file) = new_file(folder)?;
    let written = io::Write::write_all(&mut file, text.as_bytes()).and_then(|()| file.sync_all());
    drop(file);
    let result = written.and_then(|()| std::fs::rename(&unfinished, path));
    if result.is_err() {
        // Best effort: the problem itself is reported.
        let _ = std::fs::remove_file(&unfinished);
    }
    result
}

/// Creates a file for a while under a name that nothing else has: what is there already, also
/// a link, stays untouched.
fn new_file(folder: &Path) -> io::Result<(PathBuf, File)> {
    /// A program that crashed can leave a few behind.
    const TRIES: usize = 100;
    static COUNT: AtomicU64 = AtomicU64::new(0);
    let mut taken = io::ErrorKind::AlreadyExists.into();
    for _ in 0..TRIES {
        let n = COUNT.fetch_add(1, Ordering::Relaxed);
        let path = folder.join(format!(".{}-{n}.part", std::process::id()));
        match File::create_new(&path) {
            Ok(file) => return Ok((path, file)),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => taken = e,
            Err(e) => return Err(e),
        }
    }
    Err(taken)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_has_the_name_of_an_unfinished_file_stays() {
        let root = std::env::temp_dir().join(format!("soundify-parts-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        // Other tests count too, so more names than they use up.
        let parts: Vec<_> = (0..90)
            .map(|n| root.join(format!(".{}-{n}.part", std::process::id())))
            .collect();
        for part in &parts {
            std::fs::write(part, "other").unwrap();
        }
        write_whole(&root.join("a.txt"), "mine").unwrap();
        assert_eq!(std::fs::read_to_string(root.join("a.txt")).unwrap(), "mine");
        for part in &parts {
            assert_eq!(std::fs::read_to_string(part).unwrap(), "other");
        }
        // Nothing unfinished is left behind.
        assert_eq!(std::fs::read_dir(&root).unwrap().count(), parts.len() + 1);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn favourites_of_app_and_plugin_at_the_same_time_are_all_kept() {
        let root = std::env::temp_dir().join(format!("soundify-stars-{}", std::process::id()));
        std::thread::scope(|scope| {
            for program in 0..4 {
                let root = &root;
                scope.spawn(move || {
                    for i in 0..10 {
                        let folder = PresetFolder::at(root);
                        folder.toggle_favourite(&format!("{program}-{i}")).unwrap();
                    }
                });
            }
        });
        assert_eq!(PresetFolder::at(&root).favourites().unwrap().len(), 40);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_program_that_hangs_does_not_stop_the_favourites() {
        let root = std::env::temp_dir().join(format!("soundify-hang-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let other = File::create(root.join("favourites.lock")).unwrap();
        other.lock().unwrap();
        let (sender, done) = std::sync::mpsc::channel();
        let folder = PresetFolder::at(&root);
        std::thread::spawn(move || sender.send(folder.toggle_favourite("a").is_err()));
        assert_eq!(done.recv_timeout(Duration::from_secs(10)), Ok(true));
        drop(other);
        let folder = PresetFolder::at(&root);
        assert_eq!(folder.toggle_favourite("a").unwrap().len(), 1);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn pipes_instead_of_files_do_not_stop_the_window() {
        let root = std::env::temp_dir().join(format!("soundify-pipes-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        for name in ["favourites.txt", "random_wildness.txt", "favourites.lock"] {
            let made = std::process::Command::new("mkfifo")
                .arg(root.join(name))
                .status();
            assert!(made.unwrap().success());
        }
        let (sender, done) = std::sync::mpsc::channel();
        let folder = PresetFolder::at(&root);
        std::thread::spawn(move || sender.send((folder.favourites().is_err(), folder.wildness())));
        let seen = done.recv_timeout(Duration::from_secs(10));
        assert_eq!(seen, Ok((true, None)));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn presets_are_written_listed_and_read() {
        let root = std::env::temp_dir().join(format!("soundify-presets-{}", std::process::id()));
        let folder = PresetFolder::at(&root);
        assert!(folder.list().is_empty() && folder.favourites().unwrap().is_empty());
        let odd = folder.place("My/Bass", "Deep 2.0: ä");
        assert_eq!((&*odd.category, &*odd.name), ("My-Bass", "Deep 2.0- ä"));
        let other = folder.place("..", "..");
        assert!(other.path.starts_with(root.join("presets")));
        for (file, text) in [
            (&odd, "one"),
            (&odd, "two"),
            (&folder.place("A", "x"), "three"),
        ] {
            write_whole(&file.path, text).unwrap();
        }
        std::fs::write(root.join("presets/A/notes.txt"), "").unwrap();
        let all = folder.list();
        assert_eq!(
            all.iter().map(|p| &*p.name).collect::<Vec<_>>(),
            ["x", "Deep 2.0- ä"]
        );
        assert_eq!(all[1], odd);
        assert_eq!(read_preset(&odd.path).unwrap(), "two");
        assert!(read_preset(&root).is_err());
        folder.toggle_favourite("a").unwrap();
        folder.toggle_favourite("b c").unwrap();
        assert_eq!(folder.toggle_favourite("a").unwrap().len(), 1);
        assert!(folder.favourites().unwrap().contains("b c"));
        // What cannot be read is not replaced.
        std::fs::write(root.join("favourites.txt"), [0xFF, 0xFE]).unwrap();
        assert!(folder.toggle_favourite("a").is_err());
        assert_eq!(std::fs::read(root.join("favourites.txt")).unwrap().len(), 2);
        assert_eq!(folder.place("CON", "nul.x").name, "_nul.x");
        assert_eq!(folder.place("com1", "Console").category, "_com1");
        assert_eq!(folder.place("com1", "Console").name, "Console");
        std::fs::remove_dir_all(&root).unwrap();
    }
}
