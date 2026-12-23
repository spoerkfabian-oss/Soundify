//! The app window.

use std::sync::Arc;

use eframe::egui;
use soundify_dsp::{factory_library, Wavetable};
use soundify_model::{ParamStore, SharedState};
use soundify_ui::{theme, Editor};

use crate::sound::Sound;
use crate::update_window::{build_name, Updater};

/// Everything the window needs.
pub struct App {
    params: Arc<ParamStore>,
    shared: Arc<SharedState>,
    library: Arc<[Wavetable]>,
    sound: Sound,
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
        Self {
            sound: Sound::new(params.clone(), shared.clone()),
            params,
            shared,
            library: factory_library(),
            editor: Editor::default(),
            updater,
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.sound.keep_running();
        let status = self.sound.status();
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
            };
            self.editor
                .show(ui, &*self.params, &self.shared, &self.library, extra);
        });
        self.updater.show(ctx);
        // The meter and the voice count move by themselves.
        ctx.request_repaint();
    }
}
