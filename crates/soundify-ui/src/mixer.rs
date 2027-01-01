//! The mixer: loudness, place and way of every sound source.

use egui::{vec2, Color32, RichText, Ui};
use soundify_dsp::{CHAIN_NAMES, FILTER_COUNT, FILTER_SOURCES};
use soundify_model::{OscParam, Oscillator, ParamAccess, ParamId};

use crate::editor::{section, switch, title};
use crate::effects_panel::menu;
use crate::filter_panel::series_button;
use crate::knob::knob;
use crate::sources::Sound;
use crate::theme;

/// One source. `place` is its place among the sources of the filters.
struct Strip {
    name: &'static str,
    accent: Color32,
    enabled: ParamId,
    level: ParamId,
    pan: Option<ParamId>,
    place: usize,
}

fn strips() -> [Strip; 5] {
    let oscillator = |o: Oscillator, name, accent, place| Strip {
        name,
        accent,
        enabled: ParamId::osc(o, OscParam::Enabled),
        level: ParamId::osc(o, OscParam::Level),
        pan: Some(ParamId::osc(o, OscParam::Pan)),
        place,
    };
    [
        oscillator(Oscillator::A, "OSC A", theme::ACCENT_A, 0),
        oscillator(Oscillator::B, "OSC B", theme::ACCENT_B, 1),
        oscillator(Oscillator::C, "OSC C", theme::ACCENT_C, 4),
        Strip {
            name: "SUB",
            accent: theme::ACCENT_SUB,
            enabled: ParamId::SUB_ENABLED,
            level: ParamId::SUB_LEVEL,
            pan: None,
            place: 2,
        },
        Strip {
            name: "NOISE",
            accent: theme::ACCENT_NOISE,
            enabled: ParamId::NOISE_ENABLED,
            level: ParamId::NOISE_LEVEL,
            pan: None,
            place: 3,
        },
    ]
}

/// Whether the mixer has a knob for this.
pub fn shows(id: ParamId) -> bool {
    let of_strip = |s: &Strip| s.level == id || s.pan == Some(id);
    strips().iter().any(of_strip) || (0..FILTER_COUNT).any(|f| ParamId::filter(f).cutoff == id)
}

/// Draws all strips with a fixed height.
pub fn mixer(ui: &mut Ui, sound: &Sound, height: f32) {
    let strips = strips();
    // One more column for the filters.
    ui.columns(strips.len() + 1, |columns| {
        for (ui, strip) in columns.iter_mut().zip(&strips) {
            section(ui, |ui| {
                ui.set_min_height(height - 20.0);
                source(ui, sound, strip);
            });
        }
        if let Some(ui) = columns.last_mut() {
            section(ui, |ui| {
                ui.set_min_height(height - 20.0);
                filters(ui, sound);
            });
        }
    });
}

fn source(ui: &mut Ui, sound: &Sound, strip: &Strip) {
    let params = sound.params;
    let on = params.get(strip.enabled) >= 0.5;
    let accent = if on { strip.accent } else { theme::TEXT_DIM };
    ui.horizontal(|ui| {
        switch(ui, params, strip.enabled);
        title(ui, strip.name, accent);
    });
    ui.add_space(14.0);
    ui.vertical_centered(|ui| {
        knob(ui, sound, strip.level, accent);
        ui.add_space(6.0);
        match strip.pan {
            Some(pan) => {
                knob(ui, sound, pan, accent);
            }
            // The next row stays in line.
            None => ui.add_space(74.0),
        }
        ui.add_space(12.0);
        for which in 0..FILTER_COUNT {
            let id = ParamId::filter(which).sources[strip.place];
            let name = format!("Filter {}", which + 1);
            let hint = format!("Send it through filter {}", which + 1);
            toggle(ui, params, id, &name, &hint, strip.accent);
        }
        output(ui, params, strip.place);
    });
}

/// The effect chain that a source or a filter goes to.
fn output(ui: &mut Ui, params: &dyn ParamAccess, place: usize) {
    let id = ParamId::output(place);
    let hint = if place < FILTER_SOURCES {
        "The effects it goes through, as far as no filter takes it"
    } else {
        "The effects that the filtered sound goes through"
    };
    // A menu does not center itself.
    ui.allocate_ui(vec2(62.0, 24.0), |ui| {
        menu(ui, params, id, &CHAIN_NAMES, 62.0).on_hover_text(hint);
    });
}

fn filters(ui: &mut Ui, sound: &Sound) {
    let params = sound.params;
    for which in 0..FILTER_COUNT {
        let p = ParamId::filter(which);
        let on = params.get(p.enabled) >= 0.5;
        let accent = theme::ACCENT_FILTERS[which];
        let accent = if on { accent } else { theme::TEXT_DIM };
        ui.horizontal(|ui| {
            switch(ui, params, p.enabled);
            title(ui, &format!("FILTER {}", which + 1), accent);
        });
        ui.vertical_centered(|ui| {
            knob(ui, sound, p.cutoff, accent);
            output(ui, params, FILTER_SOURCES + which);
        });
        ui.add_space(8.0);
    }
    ui.vertical_centered(|ui| series_button(ui, params));
}

/// A button that stays pressed.
pub fn toggle(
    ui: &mut Ui,
    params: &dyn ParamAccess,
    id: ParamId,
    name: &str,
    hint: &str,
    color: Color32,
) {
    let on = params.get(id) >= 0.5;
    let (text, fill) = if on {
        (theme::BACKGROUND, color)
    } else {
        (theme::TEXT_DIM, theme::WELL)
    };
    let text = RichText::new(name).font(theme::small_font()).color(text);
    let button = egui::Button::new(text)
        .fill(fill)
        .min_size(vec2(62.0, 24.0));
    if ui.add(button).on_hover_text(hint).clicked() {
        params.change(id, if on { 0.0 } else { 1.0 });
    }
}
