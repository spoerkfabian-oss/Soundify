//! The app window.

use std::sync::Arc;

use eframe::egui;
use soundify_dsp::factory_library;
use soundify_model::{MidiSource, ParamStore, SharedState};
use soundify_services::midi::{MidiDevices, MidiInputs};
use soundify_ui::{theme, Editor};

use crate::sound::Sound;
use crate::update_window::{build_name, Updater};

/// Everything the window needs.
pub struct App {
    params: Arc<ParamStore>,
    shared: Arc<SharedState>,
    sound: Sound,
    midi: MidiInputs,
    editor: Editor,
    updater: Updater,
}

impl App {
    /// Starts the sound and looks for updates.
    pub fn new(ctx: &egui::Context) -> Self {
        theme::apply(ctx);
        let params = Arc::new(ParamStore::default());
        let shared = Arc::new(SharedState::default());
        let mut updater = Updater::default();
        updater.check_at_start(ctx);
        let keyboards = shared.clone();
        let midi = MidiInputs::start(move || {
            let mut keyboard = MidiSource::new(keyboards.clone());
            move |bytes: &[u8]| keyboard.receive(bytes)
        });
        Self {
            midi,
            sound: Sound::new(params.clone(), shared.clone()),
            params,
            shared,
            editor: Editor::new(true, factory_library()),
            updater,
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.sound.keep_running();
        let status = self.sound.status();
        let midi = self.midi.devices();
        let updater = &mut self.updater;
        egui::CentralPanel::default().show(ctx, |ui| {
            let extra = |ui: &mut egui::Ui| {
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
                show_midi(ui, &midi);
            };
            self.editor.show(ui, &*self.params, &self.shared, extra);
        });
        self.updater.show(ctx);
        // The meter and the voice count move by themselves.
        ctx.request_repaint();
    }
}

/// "MIDI", bright once a keyboard is there. Pointing at it shows the names.
fn show_midi(ui: &mut egui::Ui, devices: &MidiDevices) {
    let mut lines = devices.open.clone();
    let in_use = |name| format!("{name} (cannot be opened, probably used by another program)");
    lines.extend(devices.refused.iter().map(in_use));
    let label = if !devices.open.is_empty() {
        ui.colored_label(theme::ACCENT_MAIN, "MIDI")
    } else if !devices.refused.is_empty() {
        ui.colored_label(theme::WARNING, "MIDI")
    } else {
        lines.push("No MIDI keyboard found. Plug one in, it is recognized by itself.".into());
        ui.weak("MIDI")
    };
    label.on_hover_text(lines.join("\n"));
}
