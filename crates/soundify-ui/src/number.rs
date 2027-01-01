//! A small field with a name and a number, for settings that need no knob.

use egui::{pos2, vec2, Align2, Color32, Rect, Response, Sense, Stroke, StrokeKind, Ui};
use soundify_model::ParamId;

use crate::knob::respond;
use crate::sources::{assignment_menu, light_up, source_color, take_dropped, Sound};
use crate::theme;

const HEIGHT: f32 = 22.0;
/// Mouse travel in points from one end to the other.
const DRAG_POINTS: f32 = 220.0;

/// Draws the field of a parameter. It takes the mouse and modulation like a knob.
pub fn number(ui: &mut Ui, sound: &Sound, id: ParamId, width: f32, accent: Color32) -> Response {
    let (params, spec) = (sound.params, id.spec());
    let (rect, response) = ui.allocate_exact_size(vec2(width, HEIGHT), Sense::click_and_drag());
    let movement = -response.drag_delta().y / DRAG_POINTS;
    respond(ui, &response, params, id, movement);
    let active = response.hovered() || response.dragged();
    let shown = params.get(id);
    let painter = ui.painter();
    let line = if active { accent } else { theme::LINE };
    let stroke = Stroke::new(1.0_f32, line);
    painter.rect(rect, 4.0, theme::WELL, stroke, StrokeKind::Inside);
    light_up(ui, rect, sound, id);
    let font = theme::small_font();
    let left = rect.left_center() + vec2(5.0, 0.0);
    let name = painter.text(left, Align2::LEFT_CENTER, spec.label, font, theme::TEXT_DIM);
    // The unit is known here, and there is little room.
    let text = spec.text(shown);
    // Without the unit, but 2 kHz must not look like 2 Hz.
    let text = match text.strip_suffix(" kHz") {
        Some(number) => format!("{number}k"),
        None => text.split(' ').next().unwrap_or_default().to_owned(),
    };
    let text = text.as_str();
    let right = rect.right_center() - vec2(5.0, 0.0);
    let font = theme::small_font();
    let width = |text: &str| {
        let text = painter.layout_no_wrap(text.to_owned(), font.clone(), theme::TEXT);
        text.size().x
    };
    // Without decimals rather than cut off; the hint shows them.
    let whole = text.split('.').next().unwrap_or_default();
    let fits = width(text) <= right.x - name.right() - 2.0;
    let text = if fits { text } else { whole };
    let clip = Rect::from_min_max(pos2(name.right() + 2.0, rect.top()), rect.max);
    let painter = painter.with_clip_rect(clip);
    painter.text(right, Align2::RIGHT_CENTER, text, font, theme::TEXT);
    // Modulation: a line below, as wide as the way it moves.
    let x = |position: f32| rect.left() + 3.0 + position * (rect.width() - 6.0);
    let below = |y: f32| rect.bottom() - y;
    let active = sound.assigned(id).filter(|(_, a)| a.enabled);
    for (_, a) in active.take(1) {
        let (low, high) = a.range(shown);
        let stroke = Stroke::new(2.0_f32, source_color(a.source));
        ui.painter().hline(x(low)..=x(high), below(2.0), stroke);
        if let Some(now) = sound.shared.modulated_position(id) {
            let at = pos2(x(now), below(2.0));
            ui.painter().circle_filled(at, 2.5, theme::TEXT);
        }
    }
    take_dropped(ui, &response, sound, id);
    if id.part().is_some() {
        response.context_menu(|ui| assignment_menu(ui, sound, id));
    }
    response.on_hover_text(format!(
        "{}: {}\nDrag up/down, Shift = fine, double-click = default",
        spec.name,
        spec.text(shown)
    ))
}
