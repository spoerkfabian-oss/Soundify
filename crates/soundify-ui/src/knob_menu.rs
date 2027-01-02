//! The menu of a knob, and how the knob shows that it waits for a control of a MIDI keyboard.

use egui::text::{CCursor, CCursorRange};
use egui::{Response, RichText, Stroke, StrokeKind, Ui};
use soundify_model::ParamId;

use crate::knob::show_value;
use crate::sources::{assignment_menu, Sound};
use crate::theme;

/// Of the menu.
const WIDTH: f32 = 210.0;

/// The menu of the right mouse button: the exact value, modulation, and the connection with a
/// MIDI keyboard.
pub fn knob_menu(ui: &Ui, response: &Response, sound: &Sound, id: ParamId) {
    let knobs = sound.shared.midi_knobs();
    response.context_menu(|ui| {
        ui.set_min_width(WIDTH);
        ui.label(RichText::new(&id.spec().name).strong());
        value_field(ui, sound, id, response.secondary_clicked());
        if id.part().is_some() {
            assignment_menu(ui, sound, id);
        }
        if knobs.is_offered() {
            connection(ui, sound, id);
        }
    });
    if knobs.waits(id) {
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

/// What the right mouse button offers, for the explanation of a control.
pub fn menu_hint(sound: &Sound, id: ParamId) -> &'static str {
    match (id.part().is_some(), sound.shared.midi_knobs().is_offered()) {
        (true, true) => "Right-click = type a value, modulation, MIDI control",
        (true, false) => "Right-click = type a value, modulation",
        (false, true) => "Right-click = type a value, MIDI control",
        (false, false) => "Right-click = type a value",
    }
}

/// The position for a typed value. Germans type a comma, and a time without a unit has the one
/// that the knob shows at `now`.
fn typed_position(id: ParamId, now: f32, text: &str) -> Option<f32> {
    let spec = id.spec();
    let mut text = text.trim().replace(',', ".");
    if spec.exact_text(now).ends_with(" ms") && text.parse::<f32>().is_ok() {
        text.push_str(" ms");
    }
    let position = spec.parse(&text)?;
    Some(spec.nearest(position.clamp(0.0, 1.0)))
}

/// Takes a typed value with Enter. `clicked`: the menu was just asked for, maybe again.
fn value_field(ui: &mut Ui, sound: &Sound, id: ParamId, clicked: bool) {
    // The text, and the picture in which it was shown last: a menu that opens starts anew.
    let place = egui::Id::new(("typed value", id));
    let picture = ui.ctx().cumulative_pass_nr();
    let kept = ui.data(|d| d.get_temp::<(String, u64)>(place));
    let kept = kept.filter(|(_, last)| !clicked && last + 1 >= picture);
    let opened = kept.is_none();
    let now = sound.params.get(id);
    let mut text = kept.map_or_else(|| id.spec().exact_text(now), |(text, _)| text);
    let position = typed_position(id, now, &text);
    let color = position.map_or(theme::WARNING, |_| theme::TEXT);
    let edit = egui::TextEdit::singleline(&mut text)
        .char_limit(40)
        .desired_width(WIDTH - 8.0)
        .text_color(color);
    let mut output = edit.show(ui);
    let response = output.response;
    if opened {
        response.request_focus();
        let all = CCursorRange::two(CCursor::new(0), CCursor::new(text.chars().count()));
        output.state.cursor.set_char_range(Some(all));
        output.state.store(ui.ctx(), response.id);
    }
    if response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
        match typed_position(id, now, &text) {
            Some(position) => {
                sound.params.change(id, position);
                ui.close_menu();
            }
            None => response.request_focus(),
        }
    }
    response.on_hover_text("Type a value and press Enter");
    ui.data_mut(|d| d.insert_temp(place, (text, picture)));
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
    use soundify_model::{ParamAccess, ParamStore, SharedState};

    #[test]
    fn typed_values_are_understood_and_stay_in_range() {
        let master = ParamId::MASTER;
        let value = |text: &str| typed_position(master, 0.5, text).map(|p| master.spec().text(p));
        assert_eq!(value("-6,5 dB").as_deref(), Some("-6.5 dB"));
        assert_eq!(value("-6.5"), value("-6,5 dB"));
        assert_eq!(value("much"), None);
        assert_eq!(value(""), None);
        for id in ParamId::all() {
            for text in ["-1e9", "99999999", "1", "0,5", "nan", "inf"] {
                let position = typed_position(id, 0.5, text);
                assert!(position.is_none_or(|p| (0.0..=1.0).contains(&p)));
            }
            // What the field shows at first can be typed.
            let spec = id.spec();
            let position = typed_position(id, spec.default, &spec.exact_text(spec.default));
            let position = position.unwrap_or_else(|| panic!("{}", spec.key));
            assert!((position - spec.default).abs() < 0.01, "{}", spec.key);
        }
    }

    #[test]
    fn a_time_without_a_unit_has_the_one_on_the_screen() {
        let attack = ParamId::envelope(0)[0];
        let (short, long) = [5.0, 2000.0]
            .map(|ms| attack.spec().parse(&format!("{ms} ms")).unwrap())
            .into();
        let typed = |now, text| typed_position(attack, now, text);
        assert_eq!(typed(short, "200"), attack.spec().parse("200 ms"));
        assert_eq!(typed(short, "0,2 s"), typed(short, "200"));
        assert_eq!(typed(long, "1.5"), attack.spec().parse("1500 ms"));
    }

    #[test]
    fn enter_takes_the_typed_value() {
        let (params, shared) = (ParamStore::default(), SharedState::default());
        let sound = Sound {
            params: &params,
            shared: &shared,
            assignments: &[],
        };
        let ctx = egui::Context::default();
        let picture = |events: Vec<egui::Event>| {
            let input = egui::RawInput {
                events,
                ..egui::RawInput::default()
            };
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default()
                    .show(ctx, |ui| value_field(ui, &sound, ParamId::MASTER, false));
            });
        };
        let enter = || egui::Event::Key {
            key: egui::Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        let before = params.get(ParamId::MASTER);
        picture(Vec::new());
        // Replaces the old value, which is selected.
        picture(vec![egui::Event::Text("x".into())]);
        picture(vec![enter()]);
        assert_eq!(params.get(ParamId::MASTER), before);
        picture(Vec::new());
        picture(vec![egui::Event::Key {
            key: egui::Key::Backspace,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }]);
        picture(vec![egui::Event::Text("-12".into())]);
        picture(vec![enter()]);
        let master = ParamId::MASTER.spec();
        assert_eq!(
            master.text(params.get(ParamId::MASTER)),
            master.text(typed_position(ParamId::MASTER, before, "-12").unwrap())
        );
    }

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
