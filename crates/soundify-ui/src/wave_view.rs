//! Display of a wavetable: the current waveform (2D) or the whole table as a landscape (3D).

use egui::{pos2, vec2, Color32, CursorIcon, Mesh, Pos2, Rect, Rgba, Sense, Shape, Stroke, Ui};
use egui::{Painter, Vec2};
use soundify_dsp::{draw_oscillator, OscillatorSettings, Tables, OSCILLATOR_COUNT};
use soundify_model::{OscParam, Oscillator, ParamId};

use crate::knob::respond;
use crate::sources::{take_dropped, Sound};
use crate::theme;

/// Points of the current waveform.
const CYCLE_POINTS: usize = 256;
/// Frames of the landscape, whatever the table has.
const STACK_FRAMES: usize = 40;
const STACK_POINTS: usize = 128;
/// Every so many frames have a line.
const LINE_EVERY: usize = 3;
/// Part of the view that the depth takes up.
const DEPTH: Vec2 = vec2(0.24, 0.52);
/// How much narrower the last frame is than the first.
const PERSPECTIVE: f32 = 0.14;

/// Wavetable display with a cache of the frames.
#[derive(Debug, Default)]
pub struct WaveView {
    flat: bool,
    /// The settings of all oscillators it was made for, and the frames.
    stack: Option<(Oscillators, Vec<Vec<f32>>)>,
}

type Oscillators = [OscillatorSettings; OSCILLATOR_COUNT];

impl WaveView {
    /// Call when the wavetables themselves have changed.
    pub fn refresh(&mut self) {
        self.stack = None;
    }

    /// Shows only the current waveform, or the landscape.
    pub fn set_flat(&mut self, flat: bool) {
        self.flat = flat;
    }

    /// Draws an oscillator as it sounds, warp and movement included. Dragging changes the
    /// position in the table, a click switches between 2D and 3D.
    #[allow(clippy::too_many_arguments)]
    pub fn show(
        &mut self,
        ui: &mut Ui,
        size: Vec2,
        sound: &Sound,
        tables: &Tables,
        oscillators: &Oscillators,
        which: Oscillator,
        accent: Color32,
    ) {
        let (rect, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
        let id = ParamId::osc(which, OscParam::Position);
        let movement = -response.drag_delta().y / rect.height();
        respond(ui, &response, sound.params, id, movement);
        take_dropped(ui, &response, sound, id);
        if response.clicked() {
            self.flat = !self.flat;
        }
        let which = which as usize;
        let set = oscillators.get(which).map_or(0.0, |o| o.position);
        // Where a note really is, if something moves it.
        let moved = sound.shared.modulated_position(id);
        let position = moved.map_or(set, |p| id.spec().curve.value(p));

        let painter = ui.painter().with_clip_rect(rect);
        painter.rect_filled(rect, 4.0, theme::WELL);
        let mut cycle = [0.0; CYCLE_POINTS];
        draw_oscillator(tables, oscillators, which, position, &mut cycle);
        let area = if self.flat {
            let area = rect.shrink2(vec2(8.0, 16.0));
            painter.hline(
                area.x_range(),
                area.center().y,
                Stroke::new(1.0_f32, theme::LINE),
            );
            area
        } else {
            let frames = self.frames(tables, oscillators, which);
            landscape(&painter, rect, frames, accent);
            layer(rect, position)
        };
        let points = curve(&cycle, area);
        painter.add(fill(&points, area.center().y, theme::faded(accent, 0.22)));
        // A wide faint line below the thin bright one glows.
        painter.add(Shape::line(
            points.clone(),
            Stroke::new(5.0_f32, theme::faded(accent, 0.25)),
        ));
        let bright = mix(accent, Color32::WHITE, 0.45);
        painter.add(Shape::line(points, Stroke::new(2.0_f32, bright)));
        let mode = if self.flat { "2D" } else { "3D" };
        painter.text(
            rect.right_top() + vec2(-6.0, 4.0),
            egui::Align2::RIGHT_TOP,
            mode,
            theme::small_font(),
            theme::TEXT_DIM,
        );
        response
            .on_hover_cursor(CursorIcon::ResizeVertical)
            .on_hover_text("Drag up or down = WT POS, click = 2D or 3D");
    }

    /// The frames of the landscape, computed again only when the table or its shape changes.
    fn frames(&mut self, tables: &Tables, oscillators: &Oscillators, which: usize) -> &[Vec<f32>] {
        if self.stack.as_ref().is_none_or(|(o, _)| o != oscillators) {
            let frames = (0..STACK_FRAMES)
                .map(|i| {
                    let mut frame = vec![0.0; STACK_POINTS];
                    let position = i as f32 / (STACK_FRAMES - 1) as f32;
                    draw_oscillator(tables, oscillators, which, position, &mut frame);
                    frame
                })
                .collect();
            self.stack = Some((*oscillators, frames));
        }
        self.stack.as_ref().map_or(&[], |(_, frames)| frames)
    }
}

/// A surface through all frames, the first in front, with a line on some of them.
fn landscape(painter: &Painter, rect: Rect, frames: &[Vec<f32>], accent: Color32) {
    let depth = |i: usize| i as f32 / (frames.len().max(2) - 1) as f32;
    let rows: Vec<Vec<Pos2>> = frames
        .iter()
        .enumerate()
        .map(|(i, frame)| curve(frame, layer(rect, depth(i))))
        .collect();
    // From back to front, so that hills hide what lies behind them.
    for i in (0..rows.len().saturating_sub(1)).rev() {
        let mut mesh = Mesh::default();
        for (row, frame) in [(i, &frames[i]), (i + 1, &frames[i + 1])] {
            let away = 1.0 - 0.6 * depth(row);
            for (at, s) in rows[row].iter().zip(frame.iter().cycle()) {
                // High places are bright.
                let light = (0.06 + 0.4 * (0.5 + 0.5 * s).clamp(0.0, 1.0)) * away;
                mesh.colored_vertex(*at, mix(theme::WELL, accent, light));
            }
        }
        let n = rows[i].len() as u32;
        for k in 1..n {
            mesh.add_triangle(k - 1, k, n + k - 1);
            mesh.add_triangle(k, n + k, n + k - 1);
        }
        painter.add(Shape::mesh(mesh));
        // Its far edge, which the surface would otherwise cover half; the nearest frame has
        // nothing in front.
        for line in [Some(i + 1), (i == 0).then_some(0)].into_iter().flatten() {
            if line % LINE_EVERY == 0 {
                let color = mix(theme::WELL, accent, 0.75 - 0.5 * depth(line));
                let stroke = Stroke::new(1.0_f32, color);
                painter.add(Shape::line(rows[line].clone(), stroke));
            }
        }
    }
}

/// From `a` to `b` by a part of the way.
fn mix(a: Color32, b: Color32, part: f32) -> Color32 {
    (Rgba::from(a) * (1.0 - part) + Rgba::from(b) * part).into()
}

/// Where a frame is drawn in the landscape; the first frame (depth 0) is in front.
fn layer(rect: Rect, depth: f32) -> Rect {
    let area = rect.shrink2(vec2(10.0, 9.0));
    let front = area.size() * (Vec2::splat(1.0) - DEPTH);
    let size = front * (1.0 - PERSPECTIVE * depth);
    let shift = area.size() * DEPTH * depth;
    let bottom_left = area.left_bottom() + vec2(shift.x, -shift.y);
    Rect::from_min_size(bottom_left - vec2(0.0, size.y), size)
}

/// Screen points of samples from -1 to 1, closed so that the cycle ends where it starts.
pub fn curve(samples: &[f32], area: Rect) -> Vec<Pos2> {
    let n = samples.len().max(1);
    (0..=n)
        .zip(samples.iter().cycle())
        .map(|(i, s)| {
            pos2(
                area.left() + area.width() * i as f32 / n as f32,
                area.center().y - s * area.height() * 0.5,
            )
        })
        .collect()
}

/// The area between a curve and the height `zero`.
pub fn fill(points: &[Pos2], zero: f32, color: Color32) -> Shape {
    let mut mesh = Mesh::default();
    for p in points {
        let i = mesh.vertices.len() as u32;
        mesh.colored_vertex(*p, color);
        mesh.colored_vertex(pos2(p.x, zero), color);
        if i > 0 {
            mesh.add_triangle(i - 2, i - 1, i);
            mesh.add_triangle(i - 1, i, i + 1);
        }
    }
    Shape::mesh(mesh)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_stack_stays_inside_the_view() {
        let rect = Rect::from_min_size(pos2(10.0, 20.0), vec2(300.0, 150.0));
        for depth in [0.0, 0.5, 1.0] {
            assert!(rect.contains_rect(layer(rect, depth)), "{depth}");
        }
        assert!(layer(rect, 1.0).top() < layer(rect, 0.0).top());
    }

    #[test]
    fn a_curve_spans_the_area_and_is_closed() {
        let area = Rect::from_min_size(pos2(0.0, 0.0), vec2(100.0, 50.0));
        let c = curve(&[0.0, 1.0, 0.0, -1.0], area);
        assert_eq!(c.len(), 5);
        assert_eq!(c[0], pos2(0.0, 25.0));
        assert_eq!(c[1], pos2(25.0, 0.0));
        assert_eq!(c[4], pos2(100.0, 25.0));
    }
}
