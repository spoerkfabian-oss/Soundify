//! The app window.

use std::sync::Arc;

use eframe::egui;
use soundify_dsp::factory_library;
use soundify_model::{ParamStore, SharedState};
use soundify_remote::{Control, Server};
use soundify_services::library::InstrumentDownloads;
use soundify_services::settings::Settings;
use soundify_ui::{theme, Editor, EDITOR_SIZE};

use crate::last_sound::LastSound;
use crate::midi_button::MidiButton;
use crate::monitor::Monitor;
use crate::send_button::SendButton;
use crate::settings_window::{Parts, SettingsWindow};
use crate::sound::Sound;
use crate::update_window::{build_name, Updater};
use crate::window_bar::{self, rest_of_row};

/// The top row with the app's own settings and the window buttons.
const ROW_HEIGHT: f32 = 28.0;
/// Size of the window without the system's title bar.
pub const WINDOW_SIZE: egui::Vec2 = egui::vec2(EDITOR_SIZE.x, EDITOR_SIZE.y + ROW_HEIGHT);

/// The smallest window. Everything in it is then half as large.
pub const MIN_SIZE: egui::Vec2 = egui::vec2(0.5 * WINDOW_SIZE.x, 0.5 * WINDOW_SIZE.y);

/// How large everything has to be drawn to fill a window of a size.
fn zoom_for(window: egui::Vec2) -> f32 {
    let zoom = (window / WINDOW_SIZE).min_elem();
    if zoom.is_finite() {
        zoom.clamp(0.5, 4.0)
    } else {
        1.0
    }
}

/// Everything the window needs.
pub struct App {
    settings: SettingsWindow,
    monitor: Monitor,
    params: Arc<ParamStore>,
    shared: Arc<SharedState>,
    sound: Sound,
    midi: MidiButton,
    /// Only with `--send-to-musiton`, until Musiton takes the files in.
    send: Option<SendButton>,
    editor: Editor,
    updater: Updater,
    last_sound: LastSound,
    /// Lets `soundify-cli` control the sound while the app runs.
    remote: Option<Server>,
}

impl App {
    /// Starts the sound and looks for updates.
    pub fn new(ctx: &egui::Context, settings: Settings) -> Self {
        theme::apply(ctx);
        // The window's size decides.
        ctx.options_mut(|o| o.zoom_with_keyboard = false);
        let monitor = Monitor::start(settings.timesaver);
        let params = Arc::new(ParamStore::default());
        let shared = Arc::new(SharedState::default());
        shared
            .instruments()
            .set_loader(soundify_files::load_instrument);
        let last_sound = LastSound::load(&*params, &shared);
        let mut updater = Updater::default();
        if settings.updates {
            updater.check_at_start(ctx);
        }
        let mut editor = Editor::new(true, factory_library())
            .with_downloads(Box::new(InstrumentDownloads::default()));
        editor.set_flat_waves(settings.flat_waves);
        let output = settings.output.clone();
        let (midi, off) = (settings.midi, settings.midi_off.clone());
        Self {
            // First: the sound starts with these rules.
            settings: SettingsWindow::new(ctx, settings, &shared),
            monitor,
            midi: MidiButton::new(shared.clone(), midi, off),
            send: std::env::args()
                .any(|a| a == "--send-to-musiton")
                .then(SendButton::default),
            sound: Sound::new(params.clone(), shared.clone(), output),
            // After the sound: notes played before it is ready would stay silent.
            remote: start_remote(&params, &shared),
            params,
            shared,
            editor,
            updater,
            last_sound,
        }
    }
}

impl App {
    /// Makes everything as large as the window allows, and remembers the window's size.
    fn fit(&mut self, ctx: &egui::Context) {
        // In points of the system, whatever the zoom is.
        let size = ctx.screen_rect().size() * ctx.zoom_factor();
        let zoom = zoom_for(size);
        if (zoom - ctx.zoom_factor()).abs() > 1.0e-3 {
            ctx.set_zoom_factor(zoom);
        }
        let unusual = ctx.input(|i| {
            let window = i.viewport();
            [window.maximized, window.minimized, window.fullscreen].contains(&Some(true))
        });
        if !unusual && size.min_elem() > 100.0 {
            self.settings.remember_window(size);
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
        self.fit(ctx);
        if let Some(remote) = &self.remote {
            // Every few seconds is enough; the window draws about 60 times in one.
            if ctx.cumulative_pass_nr().is_multiple_of(200) {
                remote.keep_announced();
            }
        }
        let status = self.sound.status();
        let (settings, midi) = (&mut self.settings, &mut self.midi);
        let (send, params) = (&mut self.send, &self.params);
        let updater = &mut self.updater;
        let shared = &self.shared;
        let row = egui::TopBottomPanel::top("window row")
            .exact_height(ROW_HEIGHT)
            .show_separator_line(false)
            .frame(egui::Frame::new().fill(theme::PANEL));
        row.show(ctx, |ui| {
            ui.horizontal_centered(|ui| {
                ui.add_space(8.0);
                settings.button(ui);
                if midi.show(ui) {
                    settings.switch_midi(midi);
                }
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
                if let Some(send) = send {
                    send.show(ui, params, shared);
                }
                match &status {
                    Ok(rate) => ui.weak(format!("{:.1} kHz", *rate as f32 / 1000.0)),
                    Err(problem) => ui
                        .colored_label(theme::WARNING, "No sound")
                        .on_hover_text(problem),
                };
                if !settings.system_frame() {
                    let answered = send.as_ref().is_some_and(SendButton::has_answer);
                    rest_of_row(ui, if answered { "" } else { "Soundify" });
                }
            });
        });
        egui::CentralPanel::default().show(ctx, |ui| {
            soundify_profiling::zone!("Editor");
            self.editor.show(ui, &*self.params, &self.shared);
            if !settings.system_frame() {
                window_bar::frame(ui);
            }
        });
        self.settings.show(
            ctx,
            Parts {
                sound: &mut self.sound,
                midi: &mut self.midi,
                monitor: &mut self.monitor,
                editor: &mut self.editor,
                shared: &self.shared,
            },
        );
        self.last_sound.keep(&*self.params, &self.shared);
        self.updater.show(ctx);
        // The meter and the voice count move by themselves.
        ctx.request_repaint();
        soundify_profiling::frame_mark!("Frame");
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.monitor.finish();
        self.settings.save();
        self.last_sound.finish(&*self.params, &self.shared);
        if let Some(send) = &mut self.send {
            send.finish();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_grows_with_the_window_and_always_fits() {
        assert_eq!(zoom_for(WINDOW_SIZE), 1.0);
        assert_eq!(zoom_for(MIN_SIZE), 0.5);
        assert_eq!(zoom_for(2.0 * WINDOW_SIZE), 2.0);
        // Wide or high: the smaller side decides.
        assert_eq!(zoom_for(WINDOW_SIZE * egui::vec2(3.0, 1.5)), 1.5);
        assert_eq!(zoom_for(WINDOW_SIZE * egui::vec2(1.25, 3.0)), 1.25);
        assert_eq!(zoom_for(egui::Vec2::ZERO), 0.5);
        assert_eq!(zoom_for(egui::Vec2::splat(f32::NAN)), 1.0);
    }
}
