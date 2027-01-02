//! The menu of a knob, and how the knob shows that it waits for a control of a MIDI keyboard.

use egui::{Response, RichText, Stroke, StrokeKind, Ui};
use soundify_model::ParamId;

use crate::knob::show_value;
use crate::sources::{assignment_menu, Sound};
use crate::theme;

/// The menu of the right mouse button: modulation, and the connection with a MIDI keyboard.
pub fn knob_menu(ui: &Ui, response: &Response, sound: &Sound, id: ParamId) {
    let knobs = sound.shared.midi_knobs();
    let (modulated, offered) = (id.part().is_some(), knobs.is_offered());
    if modulated || offered {
        response.context_menu(|ui| {
            if modulated {
                assignment_menu(ui, sound, id);
            } else {
                ui.label(RichText::new(&id.spec().name).strong());
            }
            if offered {
                connection(ui, sound, id);
            }
        });
    }
    if knobs.waiting() == Some(id) {
        let line = Stroke::new(1.5_f32, theme::ACCENT_MAIN);
        let painter = ui.painter();
        painter.rect_stroke(response.rect, 6.0, line, StrokeKind::Inside);
        show_value(
            ui,
            response.rect,
            None,
            "Move a control of your MIDI keyboard",
        );
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            knobs.wait_for(None);
        }
    }
}

fn connection(ui: &mut Ui, sound: &Sound, id: ParamId) {
    let knobs = sound.shared.midi_knobs();
    ui.separator();
    if knobs.waiting() == Some(id) {
        if ui.button("Stop waiting for a MIDI control").clicked() {
            knobs.wait_for(None);
            ui.close_menu();
        }
        return;
    }
    let learn = ui.button("Learn MIDI control");
    let hint =
        "Click, then move a knob or slider of your MIDI keyboard: from then on it turns this one";
    if learn.on_hover_text(hint).clicked() {
        knobs.wait_for(Some(id));
        ui.close_menu();
    }
    if let Some(cc) = knobs.control_of(id) {
        if ui.button(format!("Forget MIDI control {cc}")).clicked() {
            knobs.forget(cc);
            ui.close_menu();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use soundify_model::{ParamStore, SharedState};

    #[test]
    fn a_waiting_knob_says_so_until_escape() {
        let (params, shared) = (ParamStore::default(), SharedState::default());
        let sound = Sound {
            params: &params,
            shared: &shared,
            assignments: &[],
        };
        let ctx = egui::Context::default();
        let shapes = |events: Vec<egui::Event>| {
            let input = egui::RawInput {
                events,
                ..egui::RawInput::default()
            };
            let output = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    crate::knob::knob(ui, &sound, ParamId::MASTER, theme::ACCENT_A);
                });
            });
            output.shapes.len()
        };
        let knobs = shared.midi_knobs();
        let still = shapes(Vec::new());
        knobs.wait_for(Some(ParamId::FILTER_CUTOFF));
        assert_eq!(shapes(Vec::new()), still);
        knobs.wait_for(Some(ParamId::MASTER));
        assert!(shapes(Vec::new()) > still);
        shapes(vec![egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }]);
        assert_eq!(knobs.waiting(), None);
        assert_eq!(shapes(Vec::new()), still);
    }
}
