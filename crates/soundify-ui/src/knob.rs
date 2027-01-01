//! The rotary knob.

use std::f32::consts::TAU;

use egui::{pos2, vec2, Align2, Color32, Pos2, Response, Sense, Shape, Stroke, Ui};
use soundify_model::{ParamAccess, ParamId, ParamSpec};

use crate::sources::{assignment_menu, light_up, paint_movement, take_dropped, Sound};
use crate::theme;

/// Width of a knob with its texts.
pub const KNOB_WIDTH: f32 = 62.0;
const SIZE: egui::Vec2 = vec2(KNOB_WIDTH, 74.0);
const RADIUS: f32 = 18.0;
/// Mouse travel in points from one end to the other.
const DRAG_POINTS: f32 = 180.0;
/// Shift makes the movement this much finer.
const FINE: f32 = 0.1;
/// Movement per wheel notch.
const WHEEL_STEP: f32 = 0.02;
/// The ring leaves a gap of a quarter turn at the bottom. Angles are clockwise from the right.
const START_ANGLE: f32 = TAU * 0.375;
const SWEEP: f32 = TAU * 0.75;

/// Draws the knob of a parameter and applies mouse input: drag up or down (Shift: finer),
/// mouse wheel, double click for the default.
///
/// Modulation sources can be dropped on it; the right mouse button shows its assignments.
pub fn knob(ui: &mut Ui, sound: &Sound, id: ParamId, accent: Color32) -> Response {
    let params = sound.params;
    let spec = id.spec();
    let (rect, response) = ui.allocate_exact_size(SIZE, Sense::click_and_drag());
    let movement = -response.drag_delta().y / DRAG_POINTS;
    respond(ui, &response, params, id, movement);

    light_up(ui, rect, sound, id);
    let active = response.hovered() || response.dragged();
    let shown = params.get(id);
    paint(
        ui,
        rect.center_top() + vec2(0.0, RADIUS + 5.0),
        spec,
        shown,
        accent,
        active,
    );
    let center = rect.center_top() + vec2(0.0, RADIUS + 5.0);
    paint_movement(ui, sound, id, shown, |p, further| {
        center + direction(p) * (RADIUS + further)
    });
    take_dropped(ui, &response, sound, id);
    if id.part().is_some() {
        response.context_menu(|ui| assignment_menu(ui, sound, id));
    }
    let text = |y: f32, text: &str, color: Color32| {
        let at = pos2(rect.center().x, rect.top() + y);
        ui.painter()
            .text(at, Align2::CENTER_CENTER, text, theme::small_font(), color);
    };
    text(51.0, spec.label, theme::TEXT_DIM);
    text(
        65.0,
        &spec.text(shown),
        if active { accent } else { theme::TEXT },
    );
    response.on_hover_text(format!(
        "{}\nDrag up/down, Shift = fine, double-click = default{}",
        spec.name,
        if id.part().is_some() {
            "\nRight-click = modulation"
        } else {
            ""
        }
    ))
}

/// Applies mouse input to a parameter: dragging (`movement` is the part of the whole range,
/// Shift makes it finer), mouse wheel, double click for the default.
pub fn respond(ui: &Ui, response: &Response, params: &dyn ParamAccess, id: ParamId, movement: f32) {
    let spec = id.spec();
    let position = params.get(id);
    // Stepped parameters need the exact dragged position, or slow drags would never reach
    // the next step.
    let drag_id = response.id.with("drag");
    if response.drag_started() {
        params.begin(id);
        ui.data_mut(|d| d.insert_temp(drag_id, position));
    }
    if response.dragged() {
        let fine = ui.input(|i| i.modifiers.shift);
        let before = ui.data(|d| d.get_temp(drag_id)).unwrap_or(position);
        let after = dragged(before, movement, fine);
        if after != before {
            ui.data_mut(|d| d.insert_temp(drag_id, after));
            params.set(id, snapped(spec, after));
        }
    }
    if response.drag_stopped() {
        params.end(id);
    }
    if response.double_clicked() {
        params.change(id, spec.default);
    }
    if response.hovered() && !response.dragged() {
        let notches = wheel_notches(ui);
        if notches != 0.0 {
            params.change(id, wheeled(spec, position, notches));
        }
    }
}

/// Wheel movement in notches; takes it, so nothing behind the knob scrolls.
fn wheel_notches(ui: &Ui) -> f32 {
    ui.input_mut(|i| {
        let mut notches = 0.0;
        i.events.retain(|e| match e {
            egui::Event::MouseWheel { unit, delta, .. } => {
                notches += match unit {
                    egui::MouseWheelUnit::Point => delta.y / 50.0,
                    egui::MouseWheelUnit::Line | egui::MouseWheelUnit::Page => delta.y,
                };
                false
            }
            _ => true,
        });
        // The page around the knob scrolls by this.
        i.smooth_scroll_delta = egui::Vec2::ZERO;
        notches
    })
}

/// Knob position after dragging by a part of the range.
fn dragged(position: f32, movement: f32, fine: bool) -> f32 {
    let speed = if fine { FINE } else { 1.0 };
    (position + movement * speed).clamp(0.0, 1.0)
}

/// The nearest position the parameter can have.
fn snapped(spec: &ParamSpec, position: f32) -> f32 {
    match spec.curve.step_count() {
        Some(_) => spec.curve.position(spec.curve.value(position)),
        None => position,
    }
}

/// Knob position after turning the wheel: at least one whole step for stepped parameters.
fn wheeled(spec: &ParamSpec, position: f32, notches: f32) -> f32 {
    let moved = match spec.curve.step_count() {
        Some(steps) => position + notches.signum() / steps.max(1) as f32,
        None => position + notches * WHEEL_STEP,
    };
    snapped(spec, moved.clamp(0.0, 1.0))
}

/// Where the lit part of the ring starts: at the centre for values around zero, else left.
fn ring_origin(spec: &ParamSpec) -> f32 {
    let around_zero = spec.curve.value(0.0) < 0.0;
    if around_zero {
        spec.curve.position(0.0)
    } else {
        0.0
    }
}

/// From the centre towards the place of a knob position on the ring.
fn direction(position: f32) -> egui::Vec2 {
    egui::Vec2::angled(START_ANGLE + SWEEP * position)
}

fn paint(ui: &Ui, center: Pos2, spec: &ParamSpec, position: f32, accent: Color32, active: bool) {
    let painter = ui.painter();
    let arc = |from: f32, to: f32, color: Color32| {
        const POINTS: usize = 40;
        let points = (0..=POINTS)
            .map(|i| {
                let p = from + (to - from) * i as f32 / POINTS as f32;
                center + direction(p) * RADIUS
            })
            .collect();
        painter.add(Shape::line(points, Stroke::new(3.0_f32, color)));
    };
    arc(0.0, 1.0, theme::LINE);
    let origin = ring_origin(spec);
    if (position - origin).abs() > 1.0e-3 {
        arc(origin, position, accent);
    }
    let body = if active {
        theme::LINE
    } else {
        theme::BACKGROUND
    };
    painter.circle(
        center,
        RADIUS - 5.0,
        body,
        Stroke::new(1.0_f32, theme::LINE),
    );
    let hand = direction(position);
    painter.line_segment(
        [center + hand * 4.0, center + hand * (RADIUS - 6.0)],
        Stroke::new(2.0_f32, theme::TEXT),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use soundify_model::{OscParam, Oscillator};

    fn spec(p: OscParam) -> &'static ParamSpec {
        ParamId::osc(Oscillator::A, p).spec()
    }

    #[test]
    fn dragging_up_raises_the_value_and_stops_at_the_ends() {
        assert!((dragged(0.5, 0.1, false) - 0.6).abs() < 1.0e-6);
        assert!((dragged(0.5, 0.1, true) - 0.51).abs() < 1.0e-6);
        assert_eq!(dragged(0.9, 3.0, false), 1.0);
        assert_eq!(dragged(0.1, -3.0, false), 0.0);
    }

    #[test]
    fn one_wheel_notch_is_one_step() {
        let unison = spec(OscParam::Unison);
        let from = unison.curve.position(3.0);
        assert_eq!(unison.curve.value(wheeled(unison, from, 1.0)), 4.0);
        assert_eq!(unison.curve.value(wheeled(unison, from, -0.2)), 2.0);
        assert_eq!(unison.curve.value(wheeled(unison, 1.0, 1.0)), 16.0);
    }

    #[test]
    fn values_around_zero_light_up_from_the_centre() {
        assert_eq!(ring_origin(spec(OscParam::Pan)), 0.5);
        assert_eq!(ring_origin(spec(OscParam::Fine)), 0.5);
        assert_eq!(ring_origin(spec(OscParam::Level)), 0.0);
        assert_eq!(ring_origin(spec(OscParam::Unison)), 0.0);
    }
}
