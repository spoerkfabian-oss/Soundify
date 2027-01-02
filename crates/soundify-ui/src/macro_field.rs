//! A macro: its name, which can be dragged onto knobs, above a bar to turn it.

use egui::{pos2, vec2, Align2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2};
use soundify_dsp::ModSource;
use soundify_model::ParamId;

use crate::knob::respond;
use crate::knob_menu::{knob_menu, menu_hint};
use crate::sources::{chip_at, Sound};
use crate::theme;

/// Room for one.
pub const SIZE: Vec2 = vec2(66.0, 35.0);
const NAME_HEIGHT: f32 = 17.0;
/// Mouse travel in points from one end to the other.
const DRAG_POINTS: f32 = 120.0;

/// Draws a macro and takes the mouse.
pub fn macro_field(ui: &mut Ui, sound: &Sound, number: usize) {
    let id = ParamId::macro_knob(number);
    let spec = id.spec();
    let (rect, _) = ui.allocate_exact_size(SIZE, Sense::hover());
    let name = Rect::from_min_size(rect.min, vec2(SIZE.x, NAME_HEIGHT));
    let source = ModSource::Macro(number);
    chip_at(ui, name, sound, source, spec.label, false);
    let bar = Rect::from_min_max(pos2(rect.left(), name.bottom() + 2.0), rect.max);
    let response = ui.interact(bar, ui.id().with(id), Sense::click_and_drag());
    let delta = response.drag_delta();
    respond(
        ui,
        &response,
        sound.params,
        id,
        (delta.x - delta.y) / DRAG_POINTS,
    );
    let shown = sound.params.get(id);
    let active = response.hovered() || response.dragged();
    let painter = ui.painter();
    painter.rect_filled(bar, 3.0, theme::WELL);
    let filled = Rect::from_min_size(bar.min, vec2(bar.width() * shown, bar.height()));
    painter.rect_filled(filled, 3.0, theme::faded(theme::ACCENT_MACRO, 0.55));
    let line = if active {
        theme::ACCENT_MACRO
    } else {
        theme::LINE
    };
    painter.rect_stroke(bar, 3.0, Stroke::new(1.0_f32, line), StrokeKind::Inside);
    let (font, text) = (theme::small_font(), spec.text(shown));
    painter.text(bar.center(), Align2::CENTER_CENTER, text, font, theme::TEXT);
    knob_menu(ui, &response, sound, id);
    response.on_hover_text(format!(
        "{}\nDrag, Shift = fine, double-click = default\nDrag its name onto a knob to move that knob\n{}",
        spec.name,
        menu_hint(sound, id)
    ));
}
