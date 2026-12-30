//! The sound stays as it was when the app is opened again.

use std::path::PathBuf;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use soundify_files::{read_preset, write_whole, PresetFolder};
use soundify_model::{ParamAccess, Preset, SharedState, Snapshot};

/// The sound is looked at so often, and saved once it stays the same that long.
const PAUSE: Duration = Duration::from_secs(2);

/// Saves the current sound after changes.
pub struct LastSound {
    /// None if there is no folder for it.
    file: Option<PathBuf>,
    seen: Snapshot,
    looked: Instant,
    saved: bool,
    writing: Option<JoinHandle<()>>,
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
        let text = file.as_ref().and_then(|f| read_preset(f).ok());
        // A damaged file must not keep the app from starting.
        if let Some(preset) = text.and_then(|t| Preset::from_text(&t).ok()) {
            for (part, problem) in preset.apply(params, shared) {
                eprintln!("last sound: {part}: {problem}");
            }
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
            let mut preset = sound.to_preset();
            preset.tempo = Some(sound.tempo());
            if let Err(e) = write_whole(&file, &preset.to_text()) {
                eprintln!("last sound: {e}");
            }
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
            // It cannot panic; if it did, there is nothing left to do.
            let _ = writing.join();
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
        std::fs::remove_file(&file).unwrap();
    }
}
