//! The rotary knob.

use std::f32::consts::TAU;
use std::time::Duration;

use egui::{pos2, vec2, Align2, Color32, LayerId, Order, Pos2, Rect, Response, Sense, Shape};
use egui::{Stroke, StrokeKind, Ui, Vec2};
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
/// How many seconds the exact value stays after the last movement.
const VALUE_STAYS: f64 = 0.8;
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
/// Shift makes it finer), mouse wheel, double click for the default. Shows the exact value
/// meanwhile.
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
    let mut turned = response.dragged();
    if response.double_clicked() {
        params.change(id, spec.default);
        turned = true;
    }
    if response.hovered() && !response.dragged() {
        let notches = wheel_notches(ui);
        if notches != 0.0 {
            params.change(id, wheeled(spec, position, notches));
            turned = true;
        }
    }
    // One place for all controls: only the last one shows its value.
    let place = egui::Id::new("value of a knob");
    let (now, mouse) = ui.input(|i| (i.time, i.pointer.latest_pos()));
    if turned {
        ui.data_mut(|d| d.insert_temp(place, (response.id, now, mouse)));
    }
    let last = ui.data(|d| d.get_temp::<(egui::Id, f64, Option<Pos2>)>(place));
    let Some((_, since, mouse)) = last.filter(|(control, ..)| *control == response.id) else {
        return;
    };
    if now - since < VALUE_STAYS {
        show_value(ui, response.rect, mouse, &spec.exact_text(params.get(id)));
        // To take it away in time.
        ui.ctx().request_repaint_after(Duration::from_millis(100));
    }
}

/// The value right beside a control, above everything else.
fn show_value(ui: &Ui, control: Rect, mouse: Option<Pos2>, text: &str) {
    let layer = LayerId::new(Order::Tooltip, egui::Id::new("value of a knob"));
    let painter = ui.ctx().layer_painter(layer);
    let font = egui::FontId::proportional(14.0);
    let text = painter.layout_no_wrap(text.to_owned(), font, theme::TEXT);
    let size = text.size() + vec2(14.0, 8.0);
    let rect = value_place(control, size, ui.ctx().screen_rect(), mouse);
    let line = Stroke::new(1.0_f32, theme::TEXT_DIM);
    painter.rect(rect, 5.0, theme::PANEL, line, StrokeKind::Inside);
    painter.galley(rect.min + vec2(7.0, 4.0), text, theme::TEXT);
}

/// Right of a control, or left of it at the edge of the window.
fn value_place(control: Rect, size: Vec2, screen: Rect, mouse: Option<Pos2>) -> Rect {
    const GAP: f32 = 4.0;
    /// Higher controls are pictures. Beside them it would be far from where the user looks.
    const HIGHEST_KNOB: f32 = SIZE.y;
    let (left, right, middle) = match mouse {
        Some(mouse) if control.height() > HIGHEST_KNOB => (mouse.x - 12.0, mouse.x + 12.0, mouse.y),
        _ => {
            // In line with the ring of a knob.
            let middle = control.top() + (control.height() / 2.0).min(RADIUS + 5.0);
            (control.left(), control.right(), middle)
        }
    };
    let x = if right + GAP + size.x <= screen.right() {
        right + GAP
    } else {
        left - GAP - size.x
    };
    // The mouse can leave the window while it drags.
    let furthest = (screen.right() - size.x).max(screen.left());
    let x = x.clamp(screen.left(), furthest);
    let lowest = (screen.bottom() - size.y).max(screen.top());
    let y = (middle - size.y / 2.0).clamp(screen.top(), lowest);
    Rect::from_min_size(pos2(x, y), size)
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
    use soundify_model::ParamStore;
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

    /// Two knobs side by side in a window without a screen.
    struct Window {
        params: ParamStore,
        ctx: egui::Context,
        time: f64,
    }

    const KNOBS: [ParamId; 2] = [ParamId::FILTER_CUTOFF, ParamId::FILTER_RESONANCE];

    impl Window {
        fn new() -> Self {
            Self {
                params: ParamStore::default(),
                ctx: egui::Context::default(),
                time: 0.0,
            }
        }

        /// Draws a picture. Returns whose exact values can be seen.
        fn draw(&mut self, events: Vec<egui::Event>) -> Vec<usize> {
            self.time += 0.1;
            let shared = soundify_model::SharedState::default();
            let sound = Sound {
                params: &self.params,
                shared: &shared,
                assignments: &[],
            };
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400.0, 300.0))),
                time: Some(self.time),
                events,
                ..egui::RawInput::default()
            };
            let output = self.ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        for id in KNOBS {
                            knob(ui, &sound, id, theme::ACCENT_A);
                        }
                    });
                });
            });
            let seen = |id: ParamId| {
                let exact = id.spec().exact_text(self.params.get(id));
                let is_it = |s: &Shape| matches!(s, Shape::Text(t) if t.galley.text() == exact);
                output.shapes.iter().any(|s| is_it(&s.shape))
            };
            (0..KNOBS.len()).filter(|i| seen(KNOBS[*i])).collect()
        }
    }

    const FIRST: Pos2 = pos2(30.0, 30.0);
    const SECOND: Pos2 = pos2(108.0, 30.0);

    fn moved(at: Pos2) -> egui::Event {
        egui::Event::PointerMoved(at)
    }

    fn button(at: Pos2, pressed: bool) -> egui::Event {
        egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        }
    }

    fn wheel() -> egui::Event {
        egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Line,
            delta: vec2(0.0, 1.0),
            modifiers: egui::Modifiers::NONE,
        }
    }

    #[test]
    fn the_exact_value_is_shown_only_while_turning() {
        let mut window = Window::new();
        let to = pos2(30.0, 55.0);
        assert!(window.draw(vec![]).is_empty());
        // At once, or the hint opens and takes the click.
        let pressed = vec![moved(FIRST), button(FIRST, true)];
        assert!(window.draw(pressed).is_empty());
        // The first movement only tells a drag from a click.
        window.draw(vec![moved(pos2(30.0, 45.0))]);
        assert_eq!(window.draw(vec![moved(to)]), [0]);
        let released = window.draw(vec![button(to, false)]);
        assert_eq!(released, [0], "stays for a moment");
        for _ in 0..8 {
            window.draw(vec![]);
        }
        assert!(window.draw(vec![]).is_empty());
    }

    #[test]
    fn the_wheel_shows_the_value_of_the_last_knob_only() {
        let mut window = Window::new();
        window.draw(vec![]);
        // At once, or the hint opens and lies under the mouse.
        assert_eq!(window.draw(vec![moved(FIRST), wheel()]), [0]);
        // The first one learns about it with the next picture.
        window.draw(vec![moved(SECOND), wheel()]);
        assert_eq!(window.draw(vec![]), [1]);
    }

    #[test]
    fn a_double_click_shows_the_default() {
        let mut window = Window::new();
        window.params.change(KNOBS[0], 0.9);
        window.draw(vec![]);
        window.draw(vec![moved(FIRST), button(FIRST, true)]);
        window.draw(vec![button(FIRST, false)]);
        window.draw(vec![button(FIRST, true)]);
        assert_eq!(window.draw(vec![button(FIRST, false)]), [0]);
        assert_eq!(window.params.get(KNOBS[0]), KNOBS[0].spec().default);
    }

    #[test]
    fn the_value_stays_inside_the_window() {
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(400.0, 300.0));
        let size = vec2(70.0, 24.0);
        for corner in [pos2(0.0, 0.0), pos2(338.0, 0.0), pos2(338.0, 290.0)] {
            let control = Rect::from_min_size(corner, vec2(62.0, 74.0));
            let place = value_place(control, size, screen, None);
            assert!(screen.contains_rect(place), "{place:?}");
            assert!(!place.intersects(control), "{place:?}");
        }
        // A picture as wide as the window.
        let mouse = pos2(390.0, 100.0);
        let place = value_place(screen, size, screen, Some(mouse));
        assert!(screen.contains_rect(place) && !place.contains(mouse));
        for outside in [pos2(-100.0, 500.0), pos2(1_500.0, -50.0)] {
            let place = value_place(screen, size, screen, Some(outside));
            assert!(screen.contains_rect(place), "{place:?}");
        }
        // A wide field of one line keeps its number free.
        let field = Rect::from_min_size(pos2(50.0, 50.0), vec2(150.0, 22.0));
        let place = value_place(field, size, screen, Some(field.center()));
        assert!(!place.intersects(field), "{place:?}");
    }
}
