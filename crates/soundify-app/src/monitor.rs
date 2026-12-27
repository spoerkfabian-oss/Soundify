//! The settings menu, and the profiler Timesaver that it switches on and off.

use std::path::Path;

use eframe::egui;
use soundify_profiling::Recording;
use soundify_services::settings::{default_file, Settings};
use soundify_ui::theme;

/// The recording for Timesaver, if it is not switched off.
pub struct Monitor {
    settings: Settings,
    recording: Option<Recording>,
    /// `--profile <file>` was given: writes that file until the app ends.
    to_file: bool,
    /// What went wrong last, for the menu.
    problem: Option<String>,
}

impl Monitor {
    /// Starts on the thread of the window, before the sound: threads can only join a recording
    /// that runs. If something fails, the app works as usual.
    pub fn start(settings: Settings) -> Self {
        let file = std::env::args().skip_while(|a| a != "--profile").nth(1);
        let file = file.filter(|f| f != "live");
        let mut monitor = Self {
            settings,
            recording: None,
            to_file: false,
            problem: None,
        };
        match file {
            Some(file) => {
                monitor.join(Recording::file(Path::new(&file)));
                monitor.to_file = monitor.recording.is_some();
            }
            None if settings.timesaver => monitor.join(Recording::live()),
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

    /// The console is invisible on Windows, so the menu shows it too.
    fn report(&mut self, problem: String) {
        eprintln!("{problem}");
        self.problem = Some(problem);
    }

    /// Keeps the size of the window for the next start.
    pub fn remember_window(&mut self, size: egui::Vec2) {
        let size = size.round();
        self.settings.window = Some((size.x as u32, size.y as u32));
    }

    /// The app ends.
    pub fn close(&mut self) {
        self.finish();
        self.save();
    }

    /// Writes the rest.
    fn finish(&mut self) {
        if let Some(Err(problem)) = self.recording.take().map(Recording::finish) {
            self.report(problem);
        }
    }

    /// Whether the system draws the title bar.
    pub fn system_frame(&self) -> bool {
        self.settings.system_frame
    }

    /// Draws the menu. True if the sound has to be opened again, so that its thread can join.
    pub fn show(&mut self, ui: &mut egui::Ui) -> bool {
        let mut joined = false;
        let menu = ui.menu_button("⚙", |ui| {
            if let Some(problem) = &self.problem {
                ui.set_max_width(300.0);
                ui.colored_label(theme::WARNING, problem);
            }
            let mut system = self.settings.system_frame;
            if ui
                .checkbox(&mut system, "Title bar of the system")
                .on_hover_text("If moving or resizing the window does not work here")
                .changed()
            {
                self.settings.system_frame = system;
                let ctx = ui.ctx();
                ctx.send_viewport_cmd(egui::ViewportCommand::Decorations(system));
                // Windows keeps the outer size, so that the title bar would hide a part of the
                // content.
                if !ui.input(|i| i.viewport().maximized.unwrap_or(false)) {
                    let size = ctx.screen_rect().size();
                    ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(size));
                }
                self.problem = None;
                self.save();
            }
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
        self.problem = None;
        self.finish();
        if on {
            self.join(Recording::live());
        }
        self.settings.timesaver = on;
        self.save();
    }

    fn save(&mut self) {
        let saved = default_file().map(|f| self.settings.save(&f));
        if let Some(Err(problem)) = saved {
            self.report(format!("The settings could not be saved: {problem}"));
        }
    }
}
