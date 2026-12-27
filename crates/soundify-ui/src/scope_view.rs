//! What is playing: the waveform and its frequencies.

use std::sync::Arc;

use egui::{
    pos2, vec2, Align2, Color32, Mesh, Painter, Pos2, Rect, Sense, Shape, Stroke, Ui, Vec2,
};
use realfft::{num_complex::Complex32, RealFftPlanner, RealToComplex};
use soundify_model::{SharedState, SCOPE_LEN};

use crate::theme;

/// Length of the waveform on the screen.
const WAVE_LEN: usize = 1024;
/// Frequencies at the edges, in Hz.
const RANGE_HZ: (f32, f32) = (20.0, 20_000.0);
/// Loudness at the lower edge in decibels; the upper one is full scale.
const FLOOR_DB: f32 = -84.0;
/// The curve falls by this much per second.
const FALL_DB_PER_SECOND: f32 = 70.0;
/// Places of the curve, evenly spread over the octaves.
const PLACES: usize = 240;
const LARGE: Vec2 = vec2(760.0, 170.0);

/// Both displays, small in the header and large in a window of their own.
pub struct ScopeView {
    fft: Arc<dyn RealToComplex<f32>>,
    window: Vec<f32>,
    input: Vec<f32>,
    bins: Vec<Complex32>,
    samples: [f32; SCOPE_LEN],
    /// Shown loudness in decibels.
    levels: [f32; PLACES],
    large: bool,
}

impl std::fmt::Debug for ScopeView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ScopeView").finish_non_exhaustive()
    }
}

impl Default for ScopeView {
    fn default() -> Self {
        let fft = RealFftPlanner::new().plan_fft_forward(SCOPE_LEN);
        let turn = std::f32::consts::TAU / SCOPE_LEN as f32;
        Self {
            window: (0..SCOPE_LEN)
                .map(|i| 0.5 - 0.5 * (turn * i as f32).cos())
                .collect(),
            input: fft.make_input_vec(),
            bins: fft.make_output_vec(),
            fft,
            samples: [0.0; SCOPE_LEN],
            levels: [FLOOR_DB; PLACES],
            large: false,
        }
    }
}

impl ScopeView {
    /// Draws both side by side. A click opens or closes the large ones.
    pub fn show(&mut self, ui: &mut Ui, size: Vec2, shared: &SharedState) {
        self.update(shared, ui.input(|i| i.stable_dt).min(0.1));
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        let (left, right) = rect.split_left_right_at_fraction(0.42);
        self.wave(
            &ui.painter().with_clip_rect(rect),
            left.shrink2(vec2(1.0, 0.0)),
        );
        let right = Rect::from_min_max(pos2(right.left() + 3.0, right.top()), right.max);
        self.spectrum(&ui.painter().with_clip_rect(rect), right, false);
        if response
            .on_hover_text("What is playing: waveform and frequencies. Click to see them large")
            .clicked()
        {
            self.large = !self.large;
        }
        let mut open = self.large;
        egui::Window::new("Live sound")
            .open(&mut open)
            .resizable(false)
            .collapsible(false)
            .show(ui.ctx(), |ui| {
                let (wave, _) = ui.allocate_exact_size(LARGE, Sense::hover());
                self.wave(&ui.painter().with_clip_rect(wave), wave);
                let size = LARGE + vec2(0.0, 40.0);
                let (area, response) = ui.allocate_exact_size(size, Sense::hover());
                self.spectrum(&ui.painter().with_clip_rect(area), area, true);
                if let Some(mouse) = response.hover_pos() {
                    self.name_place(ui, area, mouse);
                }
            });
        self.large &= open;
    }

    /// Reads the newest samples and measures their frequencies.
    fn update(&mut self, shared: &SharedState, seconds: f32) {
        shared.scope().read(&mut self.samples);
        for (to, (s, w)) in self
            .input
            .iter_mut()
            .zip(self.samples.iter().zip(&self.window))
        {
            *to = if s.is_finite() { s * w } else { 0.0 };
        }
        // Only fails for wrong lengths.
        if self.fft.process(&mut self.input, &mut self.bins).is_err() {
            return;
        }
        let per_bin = shared.scope().rate() / SCOPE_LEN as f32;
        for (i, shown) in self.levels.iter_mut().enumerate() {
            let place = |i: f32| frequency(i / PLACES as f32) / per_bin;
            let (from, to) = (place(i as f32), place(i as f32 + 1.0));
            let level = loudest(&self.bins, from, to);
            // A sine at full scale has a quarter of the length in its bin with this window.
            let db = 20.0 * (level / (0.25 * SCOPE_LEN as f32)).max(1.0e-6).log10();
            *shown = (*shown - FALL_DB_PER_SECOND * seconds)
                .max(db)
                .max(FLOOR_DB);
        }
    }

    fn wave(&self, painter: &Painter, rect: Rect) {
        painter.rect_filled(rect, 4.0, theme::WELL);
        let grid = Stroke::new(1.0_f32, theme::faded(theme::LINE, 0.6));
        painter.hline(rect.x_range(), rect.center().y, grid);
        let start = beginning(&self.samples);
        let shown = &self.samples[start..start + WAVE_LEN];
        // Quiet sounds are drawn larger, but silence stays a line.
        let peak = shown.iter().fold(0.1_f32, |p, s| p.max(s.abs()));
        let height = 0.44 * rect.height() / peak;
        let step = (WAVE_LEN as f32 / (2.0 * rect.width()).max(1.0)).max(1.0);
        let count = (WAVE_LEN as f32 / step) as usize;
        let line = (0..count).map(|i| {
            let x = rect.left() + rect.width() * i as f32 / count.max(1) as f32;
            let s = shown
                .get((i as f32 * step) as usize)
                .copied()
                .unwrap_or(0.0);
            pos2(x, rect.center().y - s * height)
        });
        let stroke = Stroke::new(1.5_f32, theme::ACCENT_A);
        painter.add(Shape::line(line.collect(), stroke));
    }

    fn spectrum(&self, painter: &Painter, rect: Rect, large: bool) {
        painter.rect_filled(rect, 4.0, theme::WELL);
        let grid = Stroke::new(1.0_f32, theme::faded(theme::LINE, 0.6));
        let text = |at: Pos2, align: Align2, text: &str| {
            painter.text(at, align, text, theme::small_font(), theme::TEXT_DIM);
        };
        let lines: &[(f32, &str)] = if large {
            &[
                (50.0, "50"),
                (100.0, "100"),
                (200.0, "200"),
                (500.0, "500"),
                (1_000.0, "1k"),
                (2_000.0, "2k"),
                (5_000.0, "5k"),
                (10_000.0, "10k"),
            ]
        } else {
            &[(100.0, ""), (1_000.0, ""), (10_000.0, "")]
        };
        for (hz, name) in lines {
            let x = rect.left() + rect.width() * place(*hz);
            painter.vline(x, rect.y_range(), grid);
            text(pos2(x + 3.0, rect.top() + 2.0), Align2::LEFT_TOP, name);
        }
        if large {
            for db in [-20.0, -40.0, -60.0] {
                let y = height(rect, db);
                painter.hline(rect.x_range(), y, grid);
                let name = format!("{db:.0} dB");
                text(
                    pos2(rect.right() - 3.0, y - 1.0),
                    Align2::RIGHT_BOTTOM,
                    &name,
                );
            }
        }
        let points: Vec<Pos2> = (0..PLACES)
            .map(|i| {
                let x = rect.left() + rect.width() * (i as f32 + 0.5) / PLACES as f32;
                pos2(x, height(rect, self.levels[i]))
            })
            .collect();
        painter.add(Shape::mesh(filled(&points, rect.bottom())));
        let stroke = Stroke::new(1.5_f32, theme::ACCENT_MAIN);
        painter.add(Shape::line(points, stroke));
    }

    /// Frequency, key and loudness under the mouse.
    fn name_place(&self, ui: &Ui, rect: Rect, mouse: Pos2) {
        let share = ((mouse.x - rect.left()) / rect.width()).clamp(0.0, 1.0);
        let hz = frequency(share);
        let key = 69.0 + 12.0 * (hz / 440.0).log2();
        let level = self.levels[((share * PLACES as f32) as usize).min(PLACES - 1)];
        let format = soundify_model::Format::Key;
        let text = format!(
            "{}   {}   {level:.0} dB",
            soundify_model::Format::Hertz.text(hz),
            format.text(key.round())
        );
        let painter = ui.painter().with_clip_rect(rect);
        painter.vline(
            mouse.x,
            rect.y_range(),
            Stroke::new(1.0_f32, theme::TEXT_DIM),
        );
        let (x, align) = if share < 0.7 {
            (mouse.x + 6.0, Align2::LEFT_TOP)
        } else {
            (mouse.x - 6.0, Align2::RIGHT_TOP)
        };
        let at = pos2(x, rect.top() + 20.0);
        painter.text(at, align, text, theme::small_font(), theme::TEXT);
    }
}

/// Frequency at a part of the width.
fn frequency(share: f32) -> f32 {
    RANGE_HZ.0 * (RANGE_HZ.1 / RANGE_HZ.0).powf(share)
}

/// Part of the width for a frequency.
fn place(hz: f32) -> f32 {
    (hz / RANGE_HZ.0).ln() / (RANGE_HZ.1 / RANGE_HZ.0).ln()
}

fn height(rect: Rect, db: f32) -> f32 {
    rect.top() + rect.height() * (db / FLOOR_DB).clamp(0.0, 1.0)
}

/// The loudest bin between two places. Low places lie between two bins and get a blend.
fn loudest(bins: &[Complex32], from: f32, to: f32) -> f32 {
    let level = |i: usize| bins.get(i).map_or(0.0, |b| b.norm());
    let (first, last) = (from.ceil() as usize, to.ceil() as usize);
    if first >= last {
        let i = from as usize;
        let t = from.fract();
        return level(i) * (1.0 - t) + level(i + 1) * t;
    }
    (first..last).map(level).fold(0.0, f32::max)
}

/// Where to start so that a steady sound stands still: at a rise through zero.
fn beginning(samples: &[f32; SCOPE_LEN]) -> usize {
    let last = SCOPE_LEN - WAVE_LEN;
    let searched = &samples[..last];
    // The steepest one, because a rich sound rises through zero several times per round.
    let rises = searched.windows(2).enumerate();
    let rises = rises.filter(|(_, w)| w[0] < 0.0 && w[1] >= 0.0);
    rises
        .max_by(|(_, a), (_, b)| (a[1] - a[0]).total_cmp(&(b[1] - b[0])))
        .map_or(last, |(i, _)| i + 1)
}

fn filled(points: &[Pos2], bottom: f32) -> Mesh {
    let mut mesh = Mesh::default();
    let top = theme::faded(theme::ACCENT_MAIN, 0.45);
    for p in points {
        mesh.colored_vertex(*p, top);
        mesh.colored_vertex(pos2(p.x, bottom), Color32::TRANSPARENT);
    }
    for i in 0..points.len().saturating_sub(1) as u32 {
        mesh.add_triangle(2 * i, 2 * i + 1, 2 * i + 2);
        mesh.add_triangle(2 * i + 1, 2 * i + 2, 2 * i + 3);
    }
    mesh
}

#[cfg(test)]
mod tests {
    use super::*;
    use soundify_model::{Instrument, OscParam, Oscillator, ParamId};

    #[test]
    fn a_tone_stands_at_its_frequency_and_silence_falls_away() {
        let shared = Arc::new(SharedState::default());
        let mut instrument = Instrument::new(48_000.0, shared.clone());
        // One sine without unison.
        let position = |id: ParamId| match id {
            _ if id == ParamId::osc(Oscillator::A, OscParam::Unison) => 0.0,
            _ if id == ParamId::osc(Oscillator::A, OscParam::Position) => 0.0,
            _ => id.spec().default,
        };
        let play = |instrument: &mut Instrument, blocks: usize| {
            for _ in 0..blocks {
                instrument.begin_block(position, None, true);
                instrument.process(&mut [0.0; 256], &mut [0.0; 256]);
            }
        };
        let mut view = ScopeView::default();
        instrument.note_on(81, 1.0);
        play(&mut instrument, 60);
        view.update(&shared, 0.016);
        let highest = (0..PLACES).max_by(|a, b| view.levels[*a].total_cmp(&view.levels[*b]));
        let hz = frequency((highest.unwrap() as f32 + 0.5) / PLACES as f32);
        assert!((hz / 880.0 - 1.0).abs() < 0.03, "{hz}");
        let loudest = view.levels.iter().fold(FLOOR_DB, |p, l| p.max(*l));
        assert!((-30.0..0.0).contains(&loudest), "{loudest}");
        instrument.release_all();
        play(&mut instrument, 1_000);
        view.update(&shared, 100.0);
        assert!(view.levels.iter().all(|l| *l < -80.0));
    }

    #[test]
    fn a_steady_sound_starts_at_the_same_place_of_its_round() {
        for shift in 0..100 {
            let samples = std::array::from_fn(|i| {
                let t = (i + shift) as f32 / 100.0 * std::f32::consts::TAU;
                t.sin() + 0.5 * (3.0 * t).sin()
            });
            let start = beginning(&samples);
            assert!((start + shift) % 100 <= 1, "{shift}: {start}");
        }
        assert_eq!(beginning(&[0.0; SCOPE_LEN]), SCOPE_LEN - WAVE_LEN);
    }
}
