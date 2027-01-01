//! The profiler Timesaver, which the settings switch on and off.

use std::path::Path;

use soundify_profiling::Recording;

use crate::update_window::BUILD;

/// The recording for Timesaver, if it is not switched off.
pub struct Monitor {
    recording: Option<Recording>,
    /// `--profile <file>` was given: writes that file until the app ends.
    to_file: bool,
    /// What went wrong last, for the settings.
    problem: Option<String>,
}

impl Monitor {
    /// Starts on the thread of the window, before the sound: threads can only join a recording
    /// that runs. If something fails, the app works as usual.
    pub fn start(on: bool) -> Self {
        // Before any recording: each begins with it.
        soundify_profiling::set_program("Soundify", BUILD.unwrap_or("own"));
        let file = std::env::args().skip_while(|a| a != "--profile").nth(1);
        let file = file.filter(|f| f != "live");
        let mut monitor = Self {
            recording: None,
            to_file: false,
            problem: None,
        };
        match file {
            Some(file) => {
                monitor.join(Recording::file(Path::new(&file)));
                monitor.to_file = monitor.recording.is_some();
            }
            None if on => monitor.join(Recording::live()),
            None => {}
        }
        monitor
    }

    fn join(&mut self, recording: Result<Recording, String>) {
        match recording {
            Ok(recording) => {
                self.recording = Some(recording);
                soundify_profiling::register_thread("Window");
            }
            Err(problem) => self.report(problem),
        }
    }

    /// The console is invisible on Windows, so the settings show it too.
    fn report(&mut self, problem: String) {
        eprintln!("{problem}");
        self.problem = Some(problem);
    }

    /// Writes the rest. Call when the app ends.
    pub fn finish(&mut self) {
        if let Some(Err(problem)) = self.recording.take().map(Recording::finish) {
            self.report(problem);
        }
    }

    /// What went wrong last.
    pub fn problem(&self) -> Option<&str> {
        self.problem.as_deref()
    }

    /// True if it writes a file until the app ends.
    pub fn is_file(&self) -> bool {
        self.to_file
    }

    /// What happens with the measurements now, for the settings.
    pub fn state(&self) -> &'static str {
        match &self.recording {
            None => "Off",
            Some(r) if r.keeps_crash_memory() => "On. The last seconds are kept in case of a crash",
            Some(r) if r.is_connected() => "On. Timesaver is watching",
            Some(_) => "On. Timesaver is not open",
        }
    }

    /// Lets Timesaver watch or not.
    pub fn switch(&mut self, on: bool) {
        self.problem = None;
        self.finish();
        if on {
            self.join(Recording::live());
        }
    }
}
