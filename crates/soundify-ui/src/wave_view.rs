//! Display of a wavetable: the current waveform (2D) or all frames behind each other (3D).

use egui::{pos2, vec2, Color32, Mesh, Pos2, Rect, Sense, Shape, Stroke, Ui, Vec2};
use soundify_dsp::{draw_oscillator, OscillatorSettings, Tables, OSCILLATOR_COUNT};

use crate::theme;

/// Points of the current waveform.
const CYCLE_POINTS: usize = 256;
/// Frames drawn in the 3D view, whatever the table has.
const STACK_FRAMES: usize = 28;
const STACK_POINTS: usize = 96;
/// Part of the 3D view that the depth takes up.
const DEPTH: Vec2 = vec2(0.28, 0.5);

/// Wavetable display with a cache of the 3D view's frames.
#[derive(Debug, Default)]
pub struct WaveView {
    flat: bool,
    /// The settings of both oscillators it was made for, and the frames.
    stack: Option<(Oscillators, Vec<Vec<f32>>)>,
}

type Oscillators = [OscillatorSettings; OSCILLATOR_COUNT];

impl WaveView {
    /// Call when the wavetables themselves have changed.
    pub fn refresh(&mut self) {
        self.stack = None;
    }

    /// Draws oscillator `which` as it sounds, warp included. A click switches between 2D and
    /// 3D.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        size: Vec2,
        tables: &Tables,
        oscillators: &Oscillators,
        which: usize,
        accent: Color32,
    ) {
        let position = oscillators.get(which).map_or(0.0, |o| o.position);
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        if response.clicked() {
            self.flat = !self.flat;
        }
        let painter = ui.painter().with_clip_rect(rect);
        painter.rect_filled(rect, 4.0, theme::WELL);
        let mut cycle = [0.0; CYCLE_POINTS];
        draw_oscillator(tables, oscillators, which, position, &mut cycle);
        if self.flat {
            let area = rect.shrink2(vec2(8.0, 12.0));
            let zero = area.center().y;
            painter.hline(area.x_range(), zero, Stroke::new(1.0_f32, theme::LINE));
            let points = curve(&cycle, area);
            painter.add(fill(&points, zero, theme::faded(accent, 0.25)));
            painter.add(Shape::line(points, Stroke::new(2.0_f32, accent)));
        } else {
            for (i, frame) in self
                .frames(tables, oscillators, which)
                .iter()
                .enumerate()
                .rev()
            {
                let depth = i as f32 / (STACK_FRAMES - 1) as f32;
                let color = theme::faded(accent, 0.35 - 0.2 * depth);
                let points = curve(frame, layer(rect, depth));
                painter.add(Shape::line(points, Stroke::new(1.0_f32, color)));
            }
            let points = curve(&cycle, layer(rect, position));
            painter.add(Shape::line(points, Stroke::new(2.5_f32, accent)));
        }
        painter.text(
            rect.right_top() + vec2(-6.0, 4.0),
            egui::Align2::RIGHT_TOP,
            if self.flat { "2D" } else { "3D" },
            theme::small_font(),
            theme::TEXT_DIM,
        );
        response.on_hover_text("Click to switch between 2D and 3D");
    }

    /// The frames of the 3D view, computed again only when the settings change.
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

/// Where a frame is drawn in the 3D view; the first frame (depth 0) is in front.
fn layer(rect: Rect, depth: f32) -> Rect {
    let area = rect.shrink(8.0);
    let size = area.size() * (Vec2::splat(1.0) - DEPTH);
    let front = area.left_bottom() - vec2(0.0, size.y);
    let shift = area.size() * DEPTH * depth;
    Rect::from_min_size(front + vec2(shift.x, -shift.y), size)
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
