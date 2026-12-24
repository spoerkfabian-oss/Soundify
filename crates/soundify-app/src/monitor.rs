//! Lets the profiler Timesaver watch the app, and the menu to switch that off.

use std::path::Path;

use eframe::egui;
use soundify_profiling::Recording;
use soundify_services::settings::{default_file, Settings};

/// The recording for Timesaver, if it is not switched off.
pub struct Monitor {
    settings: Settings,
    recording: Option<Recording>,
    /// `--profile <file>` was given: writes that file until the app ends.
    to_file: bool,
}

impl Monitor {
    /// Starts on the thread of the window, before the sound: threads can only join a recording
    /// that runs. If something fails, the app works as usual.
    pub fn start() -> Self {
        let settings = default_file().map_or_else(Settings::default, |f| Settings::load(&f));
        let file = std::env::args().skip_while(|a| a != "--profile").nth(1);
        let file = file.filter(|f| f != "live");
        let mut monitor = Self {
            settings,
            recording: None,
            to_file: file.is_some(),
        };
        match file {
            Some(file) => monitor.join(Recording::file(Path::new(&file))),
            None if settings.timesaver => monitor.join(Recording::live()),
            None => {}
        }
        monitor
    }

    fn join(&mut self, recording: Result<Recording, String>) {
        self.recording = recording.inspect_err(|e| eprintln!("{e}")).ok();
        soundify_profiling::register_thread("Window");
    }

    /// Writes the rest.
    pub fn finish(&mut self) {
        if let Some(Err(problem)) = self.recording.take().map(Recording::finish) {
            eprintln!("{problem}");
        }
    }

    /// Draws the menu. True if the sound has to be opened again, so that its thread can join.
    pub fn show(&mut self, ui: &mut egui::Ui) -> bool {
        let mut joined = false;
        let menu = ui.menu_button("⚙", |ui| {
            if self.to_file {
                ui.label("Recording into a file until the app is closed");
                return;
            }
            let mut on = self.settings.timesaver;
            let hint = "Shows in Timesaver how long sound and window take, to find stutters. \
                        Records only while Timesaver is open on this computer. Nothing leaves \
                        the computer.";
            if ui
                .checkbox(&mut on, "Let Timesaver watch")
                .on_hover_text(hint)
                .changed()
            {
                self.switch(on);
                joined = on;
            }
            let watched = self.recording.as_ref().is_some_and(Recording::is_connected);
            ui.weak(match (on, watched) {
                (false, _) => "Off",
                (true, false) => "Timesaver is not open",
                (true, true) => "Timesaver is watching",
            });
        });
        menu.response.on_hover_text("Settings");
        joined
    }

    fn switch(&mut self, on: bool) {
        self.finish();
        if on {
            self.join(Recording::live());
        }
        self.settings.timesaver = on;
        let saved = default_file().map(|f| self.settings.save(&f));
        if let Some(Err(problem)) = saved {
            eprintln!("the settings could not be saved: {problem}");
        }
    }
}
