//! Display of an LFO's shape, which can be drawn with the mouse.

use std::collections::VecDeque;

use egui::{pos2, vec2, Color32, Pos2, Rect, Response, Sense, Shape, Stroke, Ui, Vec2};
use soundify_dsp::{LfoPoint, LfoShape, MAX_LFO_POINTS};

use crate::theme;

/// How close to a point the mouse has to be, in pixels.
const REACH: f32 = 9.0;
/// Mouse travel from a straight line to the strongest curve.
const BEND_POINTS: f32 = 60.0;

/// What the mouse holds.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Grab {
    Point(usize),
    /// The line after this point.
    Line(usize),
}

/// Remembers what is being dragged.
#[derive(Debug, Default)]
pub struct LfoView {
    grab: Option<Grab>,
    /// What an LFO without a shape gave lately, and which one that was.
    past: VecDeque<f32>,
    past_of: usize,
}

/// Pictures that the way of a random LFO shows.
const PAST: usize = 180;

impl LfoView {
    /// Draws the way that a random LFO went lately. It has no shape to show.
    pub fn show_way(
        &mut self,
        ui: &mut Ui,
        size: Vec2,
        lfo: usize,
        value: Option<f32>,
        accent: Color32,
    ) {
        let (outer, response) = ui.allocate_exact_size(size, Sense::hover());
        let area = outer.shrink(6.0);
        let painter = ui.painter().with_clip_rect(outer);
        painter.rect_filled(outer, 4.0, theme::WELL);
        if std::mem::replace(&mut self.past_of, lfo) != lfo {
            self.past.clear();
        }
        self.past.extend(value);
        while self.past.len() > PAST {
            self.past.pop_front();
        }
        let at = |i: usize, v: f32| place(area, i as f32 / (PAST - 1) as f32, v);
        let line: Vec<Pos2> = self
            .past
            .iter()
            .enumerate()
            .map(|(i, v)| at(i, *v))
            .collect();
        match (line.last(), value) {
            (Some(end), now) => {
                let end = *end;
                painter.add(Shape::line(line, Stroke::new(2.0_f32, accent)));
                if now.is_some() {
                    painter.circle_filled(end, 3.5, theme::TEXT);
                }
            }
            (None, _) => {
                let (font, color) = (theme::small_font(), theme::TEXT_DIM);
                let text = "Assign it and play to see its way";
                painter.text(
                    outer.center(),
                    egui::Align2::CENTER_CENTER,
                    text,
                    font,
                    color,
                );
            }
        }
        response.on_hover_text("Its way in the newest note");
    }

    /// Draws the shape and a line at `phase`. Returns a new shape if the user changed it.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        size: Vec2,
        shape: &LfoShape,
        phase: Option<f32>,
        accent: Color32,
    ) -> Option<LfoShape> {
        let (outer, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
        let area = outer.shrink(6.0);
        let new = self.edit(&response, shape, area);
        let shape = new.as_ref().unwrap_or(shape);
        let painter = ui.painter().with_clip_rect(outer);
        painter.rect_filled(outer, 4.0, theme::WELL);
        let grid = Stroke::new(1.0_f32, theme::faded(theme::LINE, 0.5));
        for quarter in 1..4 {
            let at = place(area, quarter as f32 / 4.0, 0.5);
            painter.vline(at.x, area.y_range(), grid);
        }
        painter.hline(area.x_range(), area.center().y, grid);
        painter.add(Shape::line(
            outline(shape, area),
            Stroke::new(2.0_f32, accent),
        ));
        let near = response
            .hover_pos()
            .and_then(|mouse| point_near(shape, area, mouse));
        for (i, p) in shape.points().iter().enumerate() {
            let at = place(area, p.x, p.y);
            let radius = if near == Some(i) { 4.5 } else { 3.0 };
            painter.circle(at, radius, theme::WELL, Stroke::new(1.5_f32, accent));
        }
        if let Some(phase) = phase {
            let at = place(area, phase, shape.value(phase));
            painter.circle_filled(at, 3.5, theme::TEXT);
        }
        response.on_hover_text(
            "Double-click: add or remove a point\nDrag a point, or drag a line up and down to bend it",
        );
        new
    }

    fn edit(&mut self, response: &Response, shape: &LfoShape, area: Rect) -> Option<LfoShape> {
        let mouse = response.interact_pointer_pos()?;
        if response.double_clicked() {
            self.grab = None;
            return Some(with_or_without_point(shape, area, mouse));
        }
        if response.drag_started() {
            // Where the button went down, not where the mouse is by now.
            let start = mouse - response.drag_delta();
            self.grab = Some(match point_near(shape, area, start) {
                Some(i) => Grab::Point(i),
                None => Grab::Line(line_at(shape, value_at(area, start).0)),
            });
        }
        if response.drag_stopped() {
            self.grab = None;
        }
        let delta = response.drag_delta();
        if !response.dragged() || delta == Vec2::ZERO {
            return None;
        }
        Some(match self.grab? {
            Grab::Point(i) => with_moved_point(shape, i, value_at(area, mouse)),
            Grab::Line(i) => with_bent_line(shape, i, -delta.y / BEND_POINTS),
        })
    }
}

fn place(area: Rect, x: f32, y: f32) -> Pos2 {
    pos2(
        area.left() + x * area.width(),
        area.bottom() - y * area.height(),
    )
}

/// Time and value under the mouse.
fn value_at(area: Rect, mouse: Pos2) -> (f32, f32) {
    let v = (mouse - area.left_bottom()) / vec2(area.width(), -area.height());
    (v.x.clamp(0.0, 1.0), v.y.clamp(0.0, 1.0))
}

fn point_near(shape: &LfoShape, area: Rect, mouse: Pos2) -> Option<usize> {
    let distance = |p: &LfoPoint| place(area, p.x, p.y).distance(mouse);
    let points = shape.points().iter().enumerate();
    let (i, p) = points.min_by(|a, b| distance(a.1).total_cmp(&distance(b.1)))?;
    (distance(p) < REACH).then_some(i)
}

/// The number of the line at a time.
fn line_at(shape: &LfoShape, x: f32) -> usize {
    let points = shape.points();
    let next = points.partition_point(|p| p.x <= x);
    next.saturating_sub(1).min(points.len().saturating_sub(2))
}

fn with_or_without_point(shape: &LfoShape, area: Rect, mouse: Pos2) -> LfoShape {
    let mut points = shape.points().to_vec();
    match point_near(shape, area, mouse) {
        // Beginning and end stay.
        Some(i) if i > 0 && i + 1 < points.len() => {
            points.remove(i);
        }
        Some(_) => {}
        None if points.len() < MAX_LFO_POINTS => {
            let (x, y) = value_at(area, mouse);
            let i = line_at(shape, x);
            points.insert(i + 1, LfoPoint { x, y, bend: 0.0 });
        }
        None => {}
    }
    LfoShape::new(&points)
}

/// Points cannot pass each other; beginning and end move only up and down.
fn with_moved_point(shape: &LfoShape, i: usize, (x, y): (f32, f32)) -> LfoShape {
    let mut points = shape.points().to_vec();
    let last = points.len().saturating_sub(1);
    let x = match i {
        0 => 0.0,
        i if i >= last => 1.0,
        i => x.clamp(points[i - 1].x, points[i + 1].x),
    };
    if let Some(p) = points.get_mut(i) {
        *p = LfoPoint { x, y, ..*p };
    }
    LfoShape::new(&points)
}

/// Bends a line upwards (above 0) or downwards.
fn with_bent_line(shape: &LfoShape, i: usize, up: f32) -> LfoShape {
    let mut points = shape.points().to_vec();
    let end = points.get(i + 1).map_or(0.0, |p| p.y);
    if let Some(p) = points.get_mut(i) {
        let rises = end >= p.y;
        p.bend = (p.bend + if rises { -up } else { up }).clamp(-1.0, 1.0);
    }
    LfoShape::new(&points)
}

/// Follows bent lines, and has every corner exactly.
fn outline(shape: &LfoShape, area: Rect) -> Vec<Pos2> {
    const STEPS: usize = 16;
    let points = shape.points();
    let mut line = Vec::with_capacity(points.len() * STEPS);
    for pair in points.windows(2) {
        let [from, to] = pair else { continue };
        line.push(place(area, from.x, from.y));
        if from.bend != 0.0 {
            for i in 1..STEPS {
                let x = from.x + (to.x - from.x) * i as f32 / STEPS as f32;
                line.push(place(area, x, shape.value(x)));
            }
        }
        line.push(place(area, to.x, to.y));
    }
    line
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area() -> Rect {
        Rect::from_min_size(pos2(10.0, 20.0), vec2(200.0, 100.0))
    }

    #[test]
    fn double_clicks_add_and_remove_points() {
        let saw = LfoShape::ready_made(2);
        let at = place(area(), 0.25, 0.9);
        let more = with_or_without_point(&saw, area(), at);
        assert_eq!(more.points().len(), 3);
        assert!((more.value(0.25) - 0.9).abs() < 1.0e-3);
        assert_eq!(with_or_without_point(&more, area(), at), saw);
        let corner = place(area(), 0.0, 0.0);
        assert_eq!(with_or_without_point(&saw, area(), corner), saw);
        let mut full = saw;
        for i in 0..40 {
            full = with_or_without_point(&full, area(), place(area(), i as f32 / 40.0, 0.5));
        }
        assert!(full.points().len() <= MAX_LFO_POINTS);
    }

    #[test]
    fn points_keep_their_order() {
        let triangle = LfoShape::ready_made(1);
        let moved = with_moved_point(&triangle, 1, (0.8, 0.2));
        assert_eq!((moved.points()[1].x, moved.points()[1].y), (0.8, 0.2));
        let start = with_moved_point(&triangle, 0, (0.8, 0.2));
        assert_eq!((start.points()[0].x, start.points()[0].y), (0.0, 0.2));
        let end = with_moved_point(&triangle, 2, (0.1, 0.7));
        assert_eq!((end.points()[2].x, end.points()[2].y), (1.0, 0.7));
    }

    #[test]
    fn lines_bend_to_where_the_mouse_goes() {
        for ready_made in [2, 3] {
            let straight = LfoShape::ready_made(ready_made);
            let up = with_bent_line(&straight, 0, 0.5);
            let down = with_bent_line(&straight, 0, -0.5);
            assert!(up.value(0.5) > straight.value(0.5) + 0.1);
            assert!(down.value(0.5) < straight.value(0.5) - 0.1);
        }
    }
}
