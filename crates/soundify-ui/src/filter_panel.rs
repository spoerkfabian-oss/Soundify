//! The filter: its curve, knobs and the buttons that send sources through it.

use egui::{pos2, vec2, Align2, Color32, Pos2, Rect, RichText, Sense, Shape, Stroke, Ui, Vec2};
use soundify_dsp::{filter_gain, FilterSettings, FILTER_SOURCES, FILTER_TYPES};
use soundify_model::{patch, ParamAccess, ParamId};

use crate::knob::{knob, respond};
use crate::sources::Sound;
use crate::theme;

const KNOBS: [ParamId; 4] = [
    ParamId::FILTER_CUTOFF,
    ParamId::FILTER_RESONANCE,
    ParamId::FILTER_DRIVE,
    ParamId::FILTER_KEY_TRACKING,
];
/// Colours of the sources' buttons.
const COLORS: [Color32; FILTER_SOURCES] = [
    theme::ACCENT_A,
    theme::ACCENT_B,
    theme::ACCENT_SUB,
    theme::ACCENT_NOISE,
];
/// Frequencies at the edges of the curve, in Hz.
const RANGE_HZ: (f32, f32) = (20.0, 20_000.0);
/// Loudness at the lower and the upper edge, in decibels.
const RANGE_DB: (f32, f32) = (-42.0, 27.0);
/// The curve hardly depends on the sample rate, so the display uses a usual one.
const SAMPLE_RATE: f32 = 48_000.0;

/// The menu with the filter types.
pub fn choose_type(ui: &mut Ui, params: &dyn ParamAccess) {
    let id = ParamId::FILTER_TYPE;
    let chosen = patch(|id| params.get(id)).filter.kind;
    egui::ComboBox::from_id_salt("filter type")
        .selected_text(*FILTER_TYPES.get(chosen).unwrap_or(&"?"))
        .width(92.0)
        .height(300.0)
        .show_ui(ui, |ui| {
            for (i, name) in FILTER_TYPES.iter().enumerate() {
                let label = format!("{name} dB");
                if ui.selectable_label(i == chosen, label).clicked() {
                    params.change(id, id.spec().curve.position(i as f32));
                }
            }
        });
}

/// Curve, knobs and buttons.
pub fn filter_panel(ui: &mut Ui, sound: &Sound, height: f32, accent: Color32) {
    let size = vec2(ui.available_width(), height);
    let params = sound.params;
    curve(ui, sound, size, accent);
    let (first, second) = KNOBS.split_at(3);
    ui.columns(first.len(), |columns| {
        for (column, id) in columns.iter_mut().zip(first) {
            column.vertical_centered(|ui| knob(ui, sound, *id, accent));
        }
    });
    ui.horizontal(|ui| {
        // Below the first knob of the row above.
        ui.add_space(5.0);
        for id in second {
            knob(ui, sound, *id, accent);
        }
        ui.add_space(8.0);
        ui.vertical(|ui| {
            ui.add_space(6.0);
            egui::Grid::new("filter sources")
                .spacing(vec2(6.0, 6.0))
                .show(ui, |ui| {
                    for (i, (id, color)) in
                        ParamId::FILTER_SOURCES.into_iter().zip(COLORS).enumerate()
                    {
                        source_button(ui, params, id, color);
                        if i % 2 == 1 {
                            ui.end_row();
                        }
                    }
                });
        });
    });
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
        .min_size(vec2(62.0, 24.0));
    let name = match label {
        "A" | "B" => format!("oscillator {label}"),
        _ => label.to_lowercase(),
    };
    let hint = format!("Send {name} through the filter");
    if ui.add(button).on_hover_text(hint).clicked() {
        params.change(id, if on { 0.0 } else { 1.0 });
    }
}

/// Draws the curve; dragging sideways moves the cutoff.
fn curve(ui: &mut Ui, sound: &Sound, size: Vec2, accent: Color32) {
    let (rect, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
    let (params, cutoff) = (sound.params, ParamId::FILTER_CUTOFF);
    let movement = response.drag_delta().x / rect.width();
    respond(ui, &response, params, cutoff, movement);
    let settings = patch(|id| params.get(id)).filter;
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
    let knobs = [
        cutoff,
        ParamId::FILTER_RESONANCE,
        ParamId::FILTER_KEY_TRACKING,
    ];
    let moved = |id: ParamId| {
        let now = sound.shared.modulated_position(id);
        now.filter(|_| sound.assigned(id).any(|(_, a)| a.enabled))
    };
    if knobs.iter().any(|id| moved(*id).is_some()) {
        let now = patch(|id| moved(id).unwrap_or_else(|| params.get(id))).filter;
        let line = Stroke::new(1.5_f32, theme::faded(theme::TEXT, 0.6));
        painter.add(Shape::line(shape(&now, rect), line));
    }
    let points = shape(&settings, rect);
    painter.add(Shape::line(points, Stroke::new(2.0_f32, accent)));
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
        for kind in 0..FILTER_TYPES.len() {
            for cutoff_hz in [20.0, 700.0, 20_000.0] {
                for resonance in [0.0, 1.0] {
                    let settings = FilterSettings {
                        kind,
                        cutoff_hz,
                        resonance,
                        ..patch(|id| id.spec().default).filter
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
