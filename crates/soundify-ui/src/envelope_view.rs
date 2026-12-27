//! Picture of an envelope.

use egui::{pos2, vec2, Color32, Pos2, Rect, Sense, Shape, Stroke, Ui, Vec2};
use soundify_dsp::EnvelopeSettings;

use crate::theme;

/// Shares of the width for attack, decay, sustain and release at their longest.
const PARTS: [f32; 4] = [0.22, 0.22, 0.12, 0.24];
/// Shares for delay and hold.
const WAITS: [f32; 2] = [0.1, 0.1];
/// Longest time of a stage in seconds.
const LONGEST: f32 = 10.0;

/// Draws the envelope's shape.
pub fn envelope_view(ui: &mut Ui, size: Vec2, envelope: &EnvelopeSettings, accent: Color32) {
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter().rect_filled(rect, 4.0, theme::WELL);
    let points = shape(envelope, rect.shrink2(vec2(8.0, 10.0)));
    ui.painter()
        .add(Shape::line(points, Stroke::new(2.0_f32, accent)));
}

/// The outline. Times are drawn on the same curve as their knobs, so short ones are visible.
fn shape(e: &EnvelopeSettings, area: Rect) -> Vec<Pos2> {
    let width =
        |seconds: f32, part: f32| area.width() * part * (seconds / LONGEST).clamp(0.0, 1.0).cbrt();
    let [attack, decay, sustain, release] = PARTS;
    let y = |level: f32| area.bottom() - level * area.height();
    let mut x = area.left();
    let mut points = vec![pos2(x, y(0.0))];
    x += width(e.delay, WAITS[0]);
    let way = width(e.attack, attack);
    const STEPS: usize = 16;
    for i in 0..=STEPS {
        let t = i as f32 / STEPS as f32;
        points.push(pos2(x + way * t, y(e.attack_level(t))));
    }
    x += way + width(e.hold, WAITS[1]);
    points.push(pos2(x, y(1.0)));
    let mut fall = |from: f32, to: f32, width: f32| {
        const STEPS: usize = 24;
        for i in 1..=STEPS {
            let t = i as f32 / STEPS as f32;
            let level = to + (from - to) * (-6.9 * t).exp();
            points.push(pos2(x + width * t, y(level)));
        }
        x += width;
    };
    fall(1.0, e.sustain, width(e.decay, decay));
    fall(e.sustain, e.sustain, area.width() * sustain);
    fall(e.sustain, 0.0, width(e.release, release));
    points
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shape_stays_inside_the_view_for_extreme_settings() {
        let area = Rect::from_min_size(pos2(5.0, 5.0), vec2(200.0, 60.0));
        for time in [0.0, 0.01, 10.0] {
            for sustain in [0.0, 1.0] {
                let e = EnvelopeSettings {
                    attack: time,
                    decay: time,
                    sustain,
                    release: time,
                    delay: time,
                    hold: time,
                    curve: 2.0 * sustain - 1.0,
                };
                for p in shape(&e, area) {
                    assert!(area.expand(0.01).contains(p), "{e:?}: {p:?}");
                }
            }
        }
    }
}
