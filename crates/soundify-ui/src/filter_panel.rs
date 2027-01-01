//! The filters: their curve, knobs and the buttons that send sources through them.

use egui::{pos2, vec2, Align2, Color32, Pos2, Rect, RichText, Sense, Shape, Stroke, Ui, Vec2};
use soundify_dsp::{
    filter_gain, filter_morphs, FilterSettings, Part, FILTER_COUNT, FILTER_SOURCES,
};
use soundify_model::{patch, Choice, ParamAccess, ParamId};

use crate::choice_menu::choice_menu;
use crate::editor::{switch, title};
use crate::knob::{knob, respond};
use crate::mixer::toggle;
use crate::number::number;
use crate::sources::{light_up_for, Sound};
use crate::theme;

/// Colours of the sources' buttons.
const COLORS: [Color32; FILTER_SOURCES] = [
    theme::ACCENT_A,
    theme::ACCENT_B,
    theme::ACCENT_SUB,
    theme::ACCENT_NOISE,
    theme::ACCENT_C,
];
/// The order of the buttons.
const BUTTONS: [usize; FILTER_SOURCES] = [0, 1, 4, 2, 3];
/// Frequencies at the edges of the curve, in Hz.
const RANGE_HZ: (f32, f32) = (20.0, 20_000.0);
/// Loudness at the lower and the upper edge, in decibels.
const RANGE_DB: (f32, f32) = (-42.0, 27.0);
/// The curve hardly depends on the sample rate, so the display uses a usual one.
const SAMPLE_RATE: f32 = 48_000.0;

/// The section with both filters. It shows the knobs of one of them.
#[derive(Debug, Default)]
pub struct FilterPanel {
    shown: usize,
}

impl FilterPanel {
    /// Draws the section; `curve_height` is the height of the display.
    pub fn show(&mut self, ui: &mut Ui, sound: &Sound, curve_height: f32) {
        let params = sound.params;
        ui.horizontal(|ui| {
            switch(ui, params, ParamId::filter(self.shown).enabled);
            title(ui, "FILTER", accent(params, self.shown));
            for which in 0..FILTER_COUNT {
                let name = (which + 1).to_string();
                let text = RichText::new(name).font(theme::title_font());
                let text = text.color(accent(params, which));
                let button = ui.selectable_label(self.shown == which, text);
                if self.shown != which {
                    let part = Some(Part::Filter(which));
                    light_up_for(ui, button.rect, sound, |id| id.part() == part);
                }
                if button.on_hover_text("Show this filter").clicked() {
                    self.shown = which;
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                choose_type(ui, params, self.shown);
            });
        });
        let size = vec2(ui.available_width(), curve_height);
        curve(ui, sound, size, self.shown);
        let p = ParamId::filter(self.shown);
        let accent = accent(params, self.shown);
        ui.horizontal(|ui| {
            for id in [p.cutoff, p.resonance, p.drive] {
                knob(ui, sound, id, accent);
            }
        });
        ui.horizontal_top(|ui| {
            knob(ui, sound, p.key_tracking, accent);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                let (first, second) = BUTTONS.split_at(3);
                for row in [first, second] {
                    ui.horizontal(|ui| {
                        for place in row {
                            source_button(ui, params, p.sources[*place], COLORS[*place]);
                        }
                    });
                }
                ui.horizontal(|ui| {
                    series_button(ui, params);
                    let kind = Choice::filter(self.shown).get(|id| params.get(id));
                    if filter_morphs(kind) {
                        number(ui, sound, p.morph, 82.0, accent);
                    }
                });
            });
        });
    }
}

fn accent(params: &dyn ParamAccess, which: usize) -> Color32 {
    if params.get(ParamId::filter(which).enabled) >= 0.5 {
        theme::ACCENT_FILTERS[which]
    } else {
        theme::TEXT_DIM
    }
}

/// The button that puts the filters in series.
pub fn series_button(ui: &mut Ui, params: &dyn ParamAccess) {
    let hint = "On: what leaves filter 1 goes through filter 2\nOff: both work side by side";
    let id = ParamId::FILTER_SERIES;
    toggle(ui, params, id, "1 ➡ 2", hint, theme::ACCENT_FILTERS[1]);
}

/// The menu with the filter types.
fn choose_type(ui: &mut Ui, params: &dyn ParamAccess, which: usize) {
    choice_menu(ui, params, &Choice::filter(which), 80.0, "Type");
}

fn source_button(ui: &mut Ui, params: &dyn ParamAccess, id: ParamId, color: Color32) {
    let on = params.get(id) >= 0.5;
    let label = id.spec().label;
    let text = RichText::new(label).font(theme::small_font()).color(if on {
        theme::BACKGROUND
    } else {
        theme::TEXT_DIM
    });
    let button = egui::Button::new(text)
        .fill(if on { color } else { theme::WELL })
        .min_size(vec2(if label.len() == 1 { 44.0 } else { 69.0 }, 20.0));
    let name = match label.len() {
        1 => format!("oscillator {label}"),
        _ => label.to_lowercase(),
    };
    let hint = format!("Send {name} through this filter");
    if ui.add(button).on_hover_text(hint).clicked() {
        params.change(id, if on { 0.0 } else { 1.0 });
    }
}

/// Draws the curve; dragging sideways moves the cutoff.
fn curve(ui: &mut Ui, sound: &Sound, size: Vec2, which: usize) {
    let (rect, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
    let params = sound.params;
    let p = ParamId::filter(which);
    let cutoff = p.cutoff;
    let movement = response.drag_delta().x / rect.width();
    respond(ui, &response, params, cutoff, movement);
    let filters = patch(|id| params.get(id)).filters;
    let painter = ui.painter().with_clip_rect(rect);
    painter.rect_filled(rect, 4.0, theme::WELL);
    let line = Stroke::new(1.0_f32, theme::faded(theme::LINE, 0.6));
    for (hz, name) in [(100.0, "100"), (1_000.0, "1k"), (10_000.0, "10k")] {
        let x = x_of(rect, hz);
        painter.vline(x, rect.y_range(), line);
        let at = pos2(x + 3.0, rect.bottom() - 2.0);
        let font = theme::small_font();
        painter.text(at, Align2::LEFT_BOTTOM, name, font, theme::TEXT_DIM);
    }
    painter.hline(rect.x_range(), y_of(rect, 0.0), line);
    // Where the newest note has the filter now.
    let knobs = [cutoff, p.resonance, p.key_tracking, p.morph];
    let moved = |id: ParamId| {
        let now = sound.shared.modulated_position(id);
        now.filter(|_| sound.assigned(id).any(|(_, a)| a.enabled))
    };
    if knobs.iter().any(|id| moved(*id).is_some()) {
        let now = patch(|id| moved(id).unwrap_or_else(|| params.get(id))).filters[which];
        let line = Stroke::new(1.5_f32, theme::faded(theme::TEXT, 0.6));
        painter.add(Shape::line(shape(&now, rect), line));
    }
    // The other filter stays visible behind this one.
    let other = (which + 1) % FILTER_COUNT;
    if filters[other].enabled {
        let line = Stroke::new(1.5_f32, theme::faded(accent(params, other), 0.45));
        painter.add(Shape::line(shape(&filters[other], rect), line));
    }
    let points = shape(&filters[which], rect);
    let line = Stroke::new(2.0_f32, accent(params, which));
    painter.add(Shape::line(points, line));
    response
        .on_hover_text("Drag sideways to move the cutoff, Shift = fine, double-click = default");
}

fn x_of(rect: Rect, hz: f32) -> f32 {
    let (low, high) = RANGE_HZ;
    rect.left() + rect.width() * (hz / low).ln() / (high / low).ln()
}

fn y_of(rect: Rect, db: f32) -> f32 {
    let (low, high) = RANGE_DB;
    rect.bottom() - rect.height() * (db - low) / (high - low)
}

/// One point per pixel. Parts below the display run along just under its edge.
fn shape(settings: &FilterSettings, rect: Rect) -> Vec<Pos2> {
    let (low, high) = RANGE_HZ;
    let width = rect.width().max(1.0);
    (0..=width as usize)
        .map(|i| {
            let hz = low * (high / low).powf(i as f32 / width);
            let gain = filter_gain(settings, hz, SAMPLE_RATE);
            let db = 20.0 * gain.max(1.0e-6).log10();
            let y = y_of(rect, db.clamp(RANGE_DB.0 - 5.0, RANGE_DB.1));
            pos2(rect.left() + i as f32, y)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_curve_fits_into_the_display_at_all_settings() {
        let rect = Rect::from_min_size(pos2(7.0, 9.0), vec2(230.0, 128.0));
        for kind in 0..soundify_dsp::FILTER_TYPES.len() {
            for cutoff_hz in [20.0, 700.0, 20_000.0] {
                for (resonance, morph) in [(0.0, 0.0), (1.0, 0.0), (1.0, 0.3), (0.0, 1.0)] {
                    let settings = FilterSettings {
                        kind,
                        cutoff_hz,
                        resonance,
                        morph,
                        ..FilterSettings::default()
                    };
                    let points = shape(&settings, rect);
                    let top = points.iter().fold(f32::MAX, |t, p| t.min(p.y));
                    assert!(points.iter().all(|p| p.y.is_finite()));
                    // The peak is not cut off, and something of the curve is visible.
                    assert!(top > rect.top() + 1.0, "{settings:?}");
                    assert!(top < rect.bottom(), "{settings:?}");
                }
            }
        }
    }
}
