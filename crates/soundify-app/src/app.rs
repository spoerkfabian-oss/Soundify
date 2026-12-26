//! The app window.

use std::sync::Arc;

use eframe::egui;
use soundify_dsp::factory_library;
use soundify_model::{ParamStore, SharedState};
use soundify_remote::{Control, Server};
use soundify_services::settings::Settings;
use soundify_ui::{theme, Editor, EDITOR_SIZE};

use crate::midi_button::MidiButton;
use crate::monitor::Monitor;
use crate::sound::Sound;
use crate::update_window::{build_name, Updater};
use crate::window_bar::{self, rest_of_row};

/// The top row with the app's own settings and the window buttons.
const ROW_HEIGHT: f32 = 28.0;
/// Size of the window without the system's title bar.
pub const WINDOW_SIZE: egui::Vec2 = egui::vec2(EDITOR_SIZE.x, EDITOR_SIZE.y + ROW_HEIGHT);

/// Everything the window needs.
pub struct App {
    monitor: Monitor,
    params: Arc<ParamStore>,
    shared: Arc<SharedState>,
    sound: Sound,
    midi: MidiButton,
    editor: Editor,
    updater: Updater,
    /// Lets `soundify-cli` control the sound while the app runs.
    remote: Option<Server>,
}

impl App {
    /// Starts the sound and looks for updates.
    pub fn new(ctx: &egui::Context, settings: Settings) -> Self {
        theme::apply(ctx);
        let monitor = Monitor::start(settings);
        let params = Arc::new(ParamStore::default());
        let shared = Arc::new(SharedState::default());
        let mut updater = Updater::default();
        updater.check_at_start(ctx);
        Self {
            monitor,
            midi: MidiButton::new(shared.clone()),
            sound: Sound::new(params.clone(), shared.clone()),
            // After the sound: notes played before it is ready would stay silent.
            remote: start_remote(&params, &shared),
            params,
            shared,
            editor: Editor::new(true, factory_library()),
            updater,
        }
    }
}

/// `--no-remote` leaves it out. If it fails, the app works as usual.
fn start_remote(params: &Arc<ParamStore>, shared: &Arc<SharedState>) -> Option<Server> {
    if std::env::args().any(|a| a == "--no-remote") {
        return None;
    }
    let control = Control::new(params.clone(), shared.clone());
    Server::start(&soundify_remote::default_file(), control)
        .inspect_err(|e| eprintln!("no remote control: {e}"))
        .ok()
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        soundify_profiling::zone!("Window");
        self.sound.keep_running();
        if let Some(remote) = &self.remote {
            // Every few seconds is enough; the window draws about 60 times in one.
            if ctx.cumulative_pass_nr().is_multiple_of(200) {
                remote.keep_announced();
            }
        }
        let status = self.sound.status();
        let midi = &mut self.midi;
        let updater = &mut self.updater;
        let monitor = &mut self.monitor;
        let mut reopen = false;
        let shared = &self.shared;
        let row = egui::TopBottomPanel::top("window row")
            .exact_height(ROW_HEIGHT)
            .show_separator_line(false)
            .frame(egui::Frame::new().fill(theme::PANEL));
        row.show(ctx, |ui| {
            ui.horizontal_centered(|ui| {
                ui.add_space(8.0);
                reopen = monitor.show(ui);
                midi.show(ui);
                let mut tempo = shared.tempo();
                let field = egui::DragValue::new(&mut tempo)
                    .range(20.0..=400.0)
                    .speed(0.2)
                    .fixed_decimals(0)
                    .suffix(" BPM");
                if ui
                    .add(field)
                    .on_hover_text("Tempo for LFOs with SYNC. Drag sideways, or click to type")
                    .changed()
                {
                    shared.set_tempo(tempo);
                }
                if ui
                    .button("Check for updates")
                    .on_hover_text(build_name())
                    .clicked()
                {
                    updater.check_now(ctx);
                }
                match &status {
                    Ok(rate) => ui.weak(format!("{:.1} kHz", *rate as f32 / 1000.0)),
                    Err(problem) => ui
                        .colored_label(theme::WARNING, "No sound")
                        .on_hover_text(problem),
                };
                if !monitor.system_frame() {
                    rest_of_row(ui, "Soundify");
                }
            });
        });
        egui::CentralPanel::default().show(ctx, |ui| {
            soundify_profiling::zone!("Editor");
            self.editor.show(ui, &*self.params, &self.shared);
            if !monitor.system_frame() {
                window_bar::frame(ui);
            }
        });
        if reopen {
            self.sound.reopen();
        }
        self.updater.show(ctx);
        // The meter and the voice count move by themselves.
        ctx.request_repaint();
        soundify_profiling::frame_mark!("Frame");
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.monitor.finish();
    }
}
