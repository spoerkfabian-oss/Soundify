//! Output level meter.

use egui::{Rect, Sense, Ui, Vec2};

use crate::theme;

/// Lowest level shown.
const FLOOR_DB: f32 = -60.0;
/// The bar falls by this much per second after a peak.
const FALL_DB_PER_SECOND: f32 = 30.0;
/// The clip light stays on for this long.
const CLIP_SECONDS: f32 = 1.5;

/// Level bar with a clip light.
#[derive(Debug)]
pub struct Meter {
    db: f32,
    clip_left: f32,
}

impl Default for Meter {
    fn default() -> Self {
        Self {
            db: FLOOR_DB,
            clip_left: 0.0,
        }
    }
}

impl Meter {
    /// Takes the largest level (1 = full scale) of the last `seconds`.
    fn update(&mut self, peak: f32, seconds: f32) {
        let db = 20.0 * peak.max(1.0e-6).log10();
        self.db = (self.db - FALL_DB_PER_SECOND * seconds)
            .max(db)
            .max(FLOOR_DB);
        self.clip_left = if peak > 1.0 {
            CLIP_SECONDS
        } else {
            (self.clip_left - seconds).max(0.0)
        };
    }

    /// Updates and draws the meter.
    pub fn show(&mut self, ui: &mut Ui, size: Vec2, peak: f32) {
        self.update(peak, ui.input(|i| i.stable_dt).min(0.1));
        let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
        let clipping = self.clip_left > 0.0;
        ui.painter().rect_filled(rect, 3.0, theme::WELL);
        let share = (1.0 - self.db / FLOOR_DB).clamp(0.0, 1.0);
        let bar = Rect::from_min_size(rect.min, Vec2::new(rect.width() * share, rect.height()));
        let color = if clipping {
            theme::WARNING
        } else {
            theme::ACCENT_MAIN
        };
        ui.painter().rect_filled(bar, 3.0, color);
        response.on_hover_text(if clipping {
            "Output level: too loud, turn MASTER down".to_owned()
        } else {
            format!("Output level: {:.0} dB", self.db)
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bar_jumps_up_and_falls_slowly() {
        let mut m = Meter::default();
        m.update(1.0, 0.016);
        assert!(m.db.abs() < 0.01);
        m.update(0.0, 0.5);
        assert!((m.db + 15.0).abs() < 0.01);
        m.update(0.0, 100.0);
        assert_eq!(m.db, FLOOR_DB);
    }

    #[test]
    fn clipping_stays_visible_for_a_moment() {
        let mut m = Meter::default();
        m.update(1.2, 0.016);
        m.update(0.1, 1.0);
        assert!(m.clip_left > 0.0);
        m.update(0.1, 1.0);
        assert_eq!(m.clip_left, 0.0);
    }
}
