//! The panel of the noise source with its menu of samples.

use std::sync::Arc;

use egui::{vec2, RichText, Ui};
use soundify_dsp::FACTORY_SAMPLES;
use soundify_files::{choose_recording, Pending, WavError, WavRecording};
use soundify_model::{OwnSample, ParamAccess, ParamId, SharedState};

use crate::editor::{panel, switch, title};
use crate::knob::knob;
use crate::theme;

const NOISE_KNOBS: [ParamId; 2] = [ParamId::NOISE_KIND, ParamId::NOISE_LEVEL];
const SAMPLE_KNOBS: [ParamId; 3] = [
    ParamId::NOISE_PITCH,
    ParamId::NOISE_START,
    ParamId::NOISE_LEVEL,
];
/// Inner width, the same for noise and samples, so that nothing jumps.
const WIDTH: f32 = 262.0;
/// Values of the parameter "source".
const NOISE: usize = 0;
const OWN: usize = 1;
const FIRST_BUILT_IN: usize = 2;

/// What the panel remembers that is not part of the sound.
#[derive(Default)]
pub struct NoisePanel {
    reading: Option<Pending<Result<WavRecording, WavError>>>,
    problem: Option<String>,
}

impl std::fmt::Debug for NoisePanel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NoisePanel").finish_non_exhaustive()
    }
}

impl NoisePanel {
    /// Draws the panel and takes a chosen file in.
    pub fn show(&mut self, ui: &mut Ui, params: &dyn ParamAccess, shared: &SharedState) {
        if let Some(reading) = self.reading.take_if(|r| r.is_done()) {
            if let Some(result) = reading.finish() {
                self.take(params, shared, result);
            }
        }
        if self.reading.is_some() {
            ui.ctx().request_repaint();
        }
        let on = params.get(ParamId::NOISE_ENABLED) >= 0.5;
        let accent = if on {
            theme::ACCENT_NOISE
        } else {
            theme::TEXT_DIM
        };
        panel().show(ui, |ui| {
            ui.vertical(|ui| {
                ui.set_width(WIDTH);
                ui.horizontal(|ui| {
                    switch(ui, params, ParamId::NOISE_ENABLED);
                    title(ui, "NOISE", accent);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        self.menu(ui, params, shared);
                    });
                });
                ui.horizontal(|ui| {
                    if source(params) == NOISE {
                        for id in NOISE_KNOBS {
                            knob(ui, params, id, accent);
                        }
                        return;
                    }
                    for id in SAMPLE_KNOBS {
                        knob(ui, params, id, accent);
                    }
                    ui.vertical(|ui| {
                        ui.add_space(8.0);
                        toggle(
                            ui,
                            params,
                            ParamId::NOISE_LOOP,
                            "Starts the sample again at its end",
                        );
                        toggle(
                            ui,
                            params,
                            ParamId::NOISE_KEY_TRACKING,
                            "The sample follows the played note; C4 plays it as recorded",
                        );
                    });
                });
            });
        });
    }

    fn menu(&mut self, ui: &mut Ui, params: &dyn ParamAccess, shared: &SharedState) {
        let now = source(params);
        let own = shared.own_sample().get(0);
        let current = match (now, &own) {
            (OWN, Some(own)) => own.name().to_owned(),
            _ => ParamId::NOISE_SOURCE
                .spec()
                .text(params.get(ParamId::NOISE_SOURCE)),
        };
        egui::ComboBox::from_id_salt("noise source")
            .width(120.0)
            .truncate()
            .selected_text(current)
            .show_ui(ui, |ui| {
                if ui.selectable_label(now == NOISE, "Noise").clicked() {
                    choose(params, NOISE);
                }
                ui.separator();
                for (i, (name, texture)) in FACTORY_SAMPLES.iter().enumerate() {
                    let index = FIRST_BUILT_IN + i;
                    if ui.selectable_label(now == index, *name).clicked() {
                        choose(params, index);
                        set_loop(params, *texture);
                    }
                }
                ui.separator();
                if let Some(own) = &own {
                    let text = format!("{} ({:.1} s)", own.name(), own.seconds());
                    if ui.selectable_label(now == OWN, text).clicked() {
                        choose(params, OWN);
                    }
                }
                let import = ui
                    .selectable_label(false, "Import WAV…")
                    .on_hover_text("Up to 10 seconds; it is saved inside the DAW project");
                if import.clicked() && self.reading.is_none() {
                    self.problem = None;
                    self.reading = Some(choose_recording());
                }
            });
        let saved = shared.own_sample().problem(0);
        let problem = self.problem.clone().or(saved.map(|p| p.to_string()));
        if let Some(problem) = problem {
            ui.label(RichText::new("⚠").color(theme::WARNING))
                .on_hover_text(problem);
        }
    }

    fn take(
        &mut self,
        params: &dyn ParamAccess,
        shared: &SharedState,
        result: Result<WavRecording, WavError>,
    ) {
        match result {
            Ok(r) => {
                let sample = OwnSample::new(&r.name, r.sample_rate, &r.left, &r.right);
                shared.own_sample().set(0, Some(Arc::new(sample)));
                // Also if it is chosen already: so the DAW notices the change.
                choose(params, OWN);
                set_loop(params, false);
                if params.get(ParamId::NOISE_ENABLED) < 0.5 {
                    params.change(ParamId::NOISE_ENABLED, 1.0);
                }
            }
            Err(e) => self.problem = Some(e.to_string()),
        }
    }
}

fn source(params: &dyn ParamAccess) -> usize {
    let id = ParamId::NOISE_SOURCE;
    id.spec().curve.value(params.get(id)) as usize
}

fn choose(params: &dyn ParamAccess, source: usize) {
    let id = ParamId::NOISE_SOURCE;
    params.change(id, id.spec().curve.position(source as f32));
}

fn set_loop(params: &dyn ParamAccess, on: bool) {
    params.change(ParamId::NOISE_LOOP, if on { 1.0 } else { 0.0 });
}

fn toggle(ui: &mut Ui, params: &dyn ParamAccess, id: ParamId, hint: &str) {
    ui.spacing_mut().item_spacing = vec2(4.0, 6.0);
    let mut on = params.get(id) >= 0.5;
    let text = RichText::new(id.spec().label).font(theme::small_font());
    let response = ui.checkbox(&mut on, text).on_hover_text(hint);
    if response.changed() {
        params.change(id, if on { 1.0 } else { 0.0 });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use soundify_model::ParamStore;

    #[test]
    fn an_imported_file_is_heard_at_once_and_a_broken_one_changes_nothing() {
        let (params, shared) = (ParamStore::default(), SharedState::default());
        let mut panel = NoisePanel::default();
        panel.take(&params, &shared, Err(WavError::Empty));
        assert!(panel.problem.is_some());
        assert_eq!(source(&params), NOISE);
        let recording = WavRecording {
            name: "Kick".into(),
            sample_rate: 44_100,
            left: vec![0.5; 10],
            right: vec![0.5; 10],
        };
        panel.take(&params, &shared, Ok(recording));
        assert_eq!(source(&params), OWN);
        assert!(params.get(ParamId::NOISE_ENABLED) > 0.5);
        assert!(params.get(ParamId::NOISE_LOOP) < 0.5);
        assert_eq!(shared.own_sample().get(0).unwrap().name(), "Kick");
    }
}
