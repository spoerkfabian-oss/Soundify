//! The sound stays as it was when the app is opened again.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use soundify_files::{read_preset, write_whole, PresetFolder};
use soundify_model::{ParamAccess, Preset, SharedState, Snapshot};

/// The sound is looked at so often, and saved once it stays the same that long.
const PAUSE: Duration = Duration::from_secs(2);

/// Where a file that cannot be read goes, without replacing one from before.
fn aside(file: &Path) -> PathBuf {
    /// Nobody needs more; then the last one is replaced.
    const MOST: u32 = 20;
    let first = file.with_extension("unreadable");
    let more = (2..=MOST).map(|n| file.with_extension(format!("unreadable-{n}")));
    let mut names = std::iter::once(first).chain(more);
    let free = names.find(|name| name.symlink_metadata().is_err());
    free.unwrap_or_else(|| file.with_extension(format!("unreadable-{MOST}")))
}

/// Saves the current sound after changes.
pub struct LastSound {
    /// None if there is no folder for it.
    file: Option<PathBuf>,
    seen: Snapshot,
    looked: Instant,
    saved: bool,
    /// Gives whether it worked.
    writing: Option<JoinHandle<bool>>,
}

impl LastSound {
    /// Brings back the sound of the last time.
    pub fn load(params: &dyn ParamAccess, shared: &SharedState) -> Self {
        Self::from_file(
            PresetFolder::usual().map(|f| f.last_sound()),
            params,
            shared,
        )
    }

    fn from_file(file: Option<PathBuf>, params: &dyn ParamAccess, shared: &SharedState) -> Self {
        soundify_profiling::zone!("Load last sound");
        let text = file.as_ref().map(|f| read_preset(f));
        let preset = text.map(|t| t.map(|t| Preset::from_text(&t)));
        match (preset, &file) {
            (Some(Ok(Ok(preset))), _) => {
                for (part, problem) in preset.apply(params, shared) {
                    eprintln!("last sound: {part}: {problem}");
                }
            }
            (Some(Err(e)), _) if e.kind() == ErrorKind::NotFound => {}
            // Damaged or from a newer version: the app starts, and the file is not lost.
            (Some(_), Some(file)) => {
                if let Err(e) = std::fs::rename(file, aside(file)) {
                    eprintln!("last sound: {e}");
                }
            }
            _ => {}
        }
        Self {
            file,
            seen: Snapshot::take(params, shared),
            looked: Instant::now(),
            saved: true,
            writing: None,
        }
    }

    /// Call often.
    pub fn keep(&mut self, params: &dyn ParamAccess, shared: &SharedState) {
        if self.looked.elapsed() >= PAUSE {
            self.look(params, shared);
        }
    }

    fn look(&mut self, params: &dyn ParamAccess, shared: &SharedState) {
        self.looked = Instant::now();
        if self.writing.as_ref().is_some_and(JoinHandle::is_finished) {
            self.wait();
        }
        if !self.seen.is_current(params, shared) || self.seen.tempo() != shared.tempo() {
            self.seen = Snapshot::take(params, shared);
            self.saved = false;
        } else if !self.saved {
            self.save();
        }
    }

    fn save(&mut self) {
        let busy = self.writing.as_ref().is_some_and(|w| !w.is_finished());
        let Some(file) = self.file.clone().filter(|_| !busy) else {
            return;
        };
        self.saved = true;
        let sound = self.seen.clone();
        // Recordings take a moment, for which the window must not stand still.
        self.writing = Some(std::thread::spawn(move || {
            soundify_profiling::register_thread("Last sound");
            soundify_profiling::zone!("Save last sound");
            let mut preset = sound.to_preset();
            preset.tempo = Some(sound.tempo());
            let result = write_whole(&file, &preset.to_text());
            result.inspect_err(|e| eprintln!("last sound: {e}")).is_ok()
        }));
    }

    /// Saves what is not saved yet and waits for it.
    pub fn finish(&mut self, params: &dyn ParamAccess, shared: &SharedState) {
        self.wait();
        self.look(params, shared);
        if !self.saved {
            self.save();
        }
        self.wait();
    }

    fn wait(&mut self) {
        if let Some(writing) = self.writing.take() {
            // What did not work is tried again.
            self.saved &= writing.join().unwrap_or(false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use soundify_model::{ParamId, ParamStore};

    #[test]
    fn a_sound_is_there_again_and_damaged_files_are_ignored() {
        let name = format!("soundify-last-{}", std::process::id());
        let file = std::env::temp_dir().join(name);
        let open = || {
            let (params, shared) = (ParamStore::default(), SharedState::default());
            let last = LastSound::from_file(Some(file.clone()), &params, &shared);
            (last, params, shared)
        };
        let (mut last, params, shared) = open();
        last.finish(&params, &shared);
        assert!(!file.exists(), "nothing was changed");
        params.change(ParamId::MASTER, 0.3);
        shared.set_tempo(97.0);
        last.finish(&params, &shared);
        let (mut last, params, shared) = open();
        assert_eq!((params.get(ParamId::MASTER), shared.tempo()), (0.3, 97.0));
        // Without closing the app: once it stays the same.
        params.change(ParamId::MASTER, 0.6);
        last.look(&params, &shared);
        last.look(&params, &shared);
        last.wait();
        assert_eq!(open().1.get(ParamId::MASTER), 0.6);
        std::fs::write(&file, "{").unwrap();
        assert_eq!(
            open().1.get(ParamId::MASTER),
            ParamId::MASTER.spec().default
        );
        let aside = file.with_extension("unreadable");
        assert_eq!(std::fs::read(&aside).unwrap(), b"{");
        // The next one does not replace it.
        std::fs::write(&file, "[").unwrap();
        open();
        let second = file.with_extension("unreadable-2");
        assert_eq!(std::fs::read(&aside).unwrap(), b"{");
        assert_eq!(std::fs::read(&second).unwrap(), b"[");
        std::fs::remove_file(&second).unwrap();
        std::fs::remove_file(&aside).unwrap();
        // Where nothing can be written, it is tried again later.
        let (_, params, shared) = open();
        let nowhere = Some(aside.join("no folder").join("x"));
        std::fs::write(&aside, "").unwrap();
        let mut last = LastSound::from_file(nowhere, &params, &shared);
        params.change(ParamId::MASTER, 0.2);
        last.finish(&params, &shared);
        assert!(!last.saved);
        std::fs::remove_file(&aside).unwrap();
    }
}
