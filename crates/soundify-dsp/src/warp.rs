//! Warp modes that reshape the single cycle of a wavetable: Bend, Asym, PWM and Sync.
//!
//! The result is again a single cycle, so it is computed once for all notes, freed from
//! harmonics that would alias, and played like any wavetable. While a knob moves, a new
//! cycle is made every few milliseconds and blended in.

use std::sync::Arc;

use realfft::num_complex::Complex32;
use realfft::{RealFftPlanner, RealToComplex};

use crate::fm::{fm_depth, Ramp};
use crate::patch::{OscillatorSettings, MODULATORS, OSCILLATOR_COUNT};
use crate::tables::{TableRef, Tables};
use crate::wavetable::{LevelWriter, TableView, Wavetable};

/// Names of the warp modes. Part of saved sounds: never reorder.
pub const WARP_MODES: [&str; 8] = [
    "Off", "Bend +", "Bend -", "Asym +", "Asym -", "PWM", "Sync", "FM",
];

/// What happens to the waveform before it is played.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WarpMode {
    /// Nothing.
    Off,
    /// Squeezes the wave towards the middle of the cycle.
    BendIn,
    /// Squeezes the wave towards the ends of the cycle.
    BendOut,
    /// Moves the middle of the wave to the right.
    AsymRight,
    /// Moves the middle of the wave to the left.
    AsymLeft,
    /// Squeezes the wave into the first part of the cycle; the rest stands still.
    Pwm,
    /// Runs the wave faster and restarts it with every cycle (hard sync).
    Sync,
    /// The other oscillator shifts the phase (frequency modulation).
    Fm,
}

/// Steepest curve of the bend modes.
const MOST_BEND: f32 = 5.0;
/// How far the middle moves at most.
const MOST_ASYM: f32 = 0.47;
/// Part of the cycle that PWM leaves at its narrowest.
const NARROWEST: f32 = 0.03;
/// Sync speeds the wave up by this many octaves at most.
const SYNC_OCTAVES: f32 = 4.0;

impl WarpMode {
    /// The mode at a place in [`WARP_MODES`]; unknown ones are off.
    pub fn from_index(index: usize) -> Self {
        match index {
            1 => Self::BendIn,
            2 => Self::BendOut,
            3 => Self::AsymRight,
            4 => Self::AsymLeft,
            5 => Self::Pwm,
            6 => Self::Sync,
            7 => Self::Fm,
            _ => Self::Off,
        }
    }

    /// True for modes that turn one cycle into another one.
    pub(crate) fn reshapes_cycle(self) -> bool {
        !matches!(self, Self::Off | Self::Fm)
    }

    /// Where in the wave to read at phase `p`, both 0 to 1. `amount` is 0 to 1; at 0 nothing
    /// changes.
    pub(crate) fn map(self, p: f32, amount: f32) -> f32 {
        let bend = |exponent: f32| {
            if p < 0.5 {
                0.5 * (2.0 * p).powf(exponent)
            } else {
                1.0 - 0.5 * (2.0 * (1.0 - p)).max(0.0).powf(exponent)
            }
        };
        let asym = |middle: f32| {
            if p < middle {
                0.5 * p / middle
            } else {
                0.5 + 0.5 * (p - middle) / (1.0 - middle)
            }
        };
        match self {
            Self::Off | Self::Fm => p,
            Self::BendIn => bend(1.0 + (MOST_BEND - 1.0) * amount),
            Self::BendOut => bend(1.0 / (1.0 + (MOST_BEND - 1.0) * amount)),
            Self::AsymRight => asym(0.5 + MOST_ASYM * amount),
            Self::AsymLeft => asym(0.5 - MOST_ASYM * amount),
            Self::Pwm => {
                let width = 1.0 - (1.0 - NARROWEST) * amount;
                if p < width {
                    p / width
                } else {
                    0.0
                }
            }
            Self::Sync => (p * (SYNC_OCTAVES * amount).exp2()).fract(),
        }
    }

    /// How much faster than normal the wave is read at most (apart from single points).
    fn steepest(self, amount: f32) -> f32 {
        match self {
            Self::Off | Self::Fm => 1.0,
            Self::BendIn | Self::BendOut => 1.0 + (MOST_BEND - 1.0) * amount,
            Self::AsymRight | Self::AsymLeft => 0.5 / (0.5 - MOST_ASYM * amount),
            Self::Pwm => 1.0 / (1.0 - (1.0 - NARROWEST) * amount),
            Self::Sync => (SYNC_OCTAVES * amount).exp2(),
        }
    }
}

/// Samples of the cycle that is reshaped. Four times the harmonics that are kept.
const CYCLE_LEN: usize = 4096;
/// Time to blend from one reshaped cycle to the next, and so the shortest time between two.
const BLEND_SECONDS: f32 = 0.005;

/// Everything a reshaped cycle depends on.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Shape {
    mode: WarpMode,
    amount: f32,
    table: TableRef,
    position: f32,
}

/// The reshaped cycle of one oscillator. Creating it allocates; [`WarpedCycle::advance`]
/// is real-time safe.
#[derive(Clone)]
pub struct WarpedCycle {
    /// Two frames: the current cycle and the one before, taking turns.
    table: Wavetable,
    writer: LevelWriter,
    fft: Arc<dyn RealToComplex<f32>>,
    cycle: Vec<f32>,
    spectrum: Vec<Complex32>,
    scratch: Vec<Complex32>,
    shape: Option<Shape>,
    /// Frame of the current cycle, 0 or 1.
    newest: usize,
    /// Part of the blend from the older cycle that is still to come, 1 to 0.
    remaining: f32,
    /// If the last block used a mode that reshapes.
    in_use: bool,
}

impl std::fmt::Debug for WarpedCycle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WarpedCycle")
            .field("shape", &self.shape)
            .field("newest", &self.newest)
            .field("remaining", &self.remaining)
            .finish_non_exhaustive()
    }
}

impl WarpedCycle {
    /// Two silent cycles.
    pub fn new() -> Self {
        let fft = RealFftPlanner::new().plan_fft_forward(CYCLE_LEN);
        Self {
            table: Wavetable::silent("", 2),
            writer: LevelWriter::new(),
            cycle: fft.make_input_vec(),
            spectrum: fft.make_output_vec(),
            scratch: fft.make_scratch_vec(),
            fft,
            shape: None,
            newest: 0,
            remaining: 0.0,
            in_use: false,
        }
    }

    /// The two cycles, to be read at the position that [`WarpedCycle::advance`] returns.
    pub fn table(&self) -> &Wavetable {
        &self.table
    }

    /// Follows the settings during a block of `len` samples. With `jump` a new shape applies
    /// at once. A new cycle is much work: without `may_reshape` it waits for a later block,
    /// unless nothing usable is there yet. Returns the position in [`WarpedCycle::table`].
    /// `wave` is the table to reshape.
    #[allow(clippy::too_many_arguments)]
    pub fn advance(
        &mut self,
        tables: &Tables,
        wave: TableRef,
        s: &OscillatorSettings,
        len: usize,
        sample_rate: f32,
        jump: bool,
        may_reshape: bool,
    ) -> Ramp {
        let wanted = Shape {
            mode: s.warp,
            amount: s.warp_amount,
            table: wave,
            position: s.position,
        };
        // Coming from another kind of mode, the old cycle has nothing to do with the sound.
        let jump = jump || !self.in_use;
        self.in_use = s.warp.reshapes_cycle();
        if jump {
            self.remaining = 0.0;
        }
        if self.in_use
            && (jump || may_reshape)
            && self.remaining <= 0.0
            && self.shape != Some(wanted)
        {
            self.newest = 1 - self.newest.min(1);
            self.remaining = if jump { 0.0 } else { 1.0 };
            self.shape = Some(wanted);
            self.reshape(tables, &wanted);
        }
        let from = self.position();
        self.remaining = (self.remaining - len as f32 / (BLEND_SECONDS * sample_rate)).max(0.0);
        Ramp {
            from,
            to: self.position(),
        }
    }

    fn position(&self) -> f32 {
        if self.newest == 0 {
            self.remaining
        } else {
            1.0 - self.remaining
        }
    }

    fn reshape(&mut self, tables: &Tables, shape: &Shape) {
        self.cycle.fill(0.0);
        if let Some(table) = tables.get(shape.table) {
            // Leaves out harmonics that `CYCLE_LEN` samples cannot hold.
            let view = table.view(shape.mode.steepest(shape.amount) / CYCLE_LEN as f32);
            let frame = view.frame_position(shape.position);
            for (i, s) in self.cycle.iter_mut().enumerate() {
                let p = i as f32 / CYCLE_LEN as f32;
                *s = view.read(to_phase(shape.mode.map(p, shape.amount)), frame);
            }
        }
        let done =
            self.fft
                .process_with_scratch(&mut self.cycle, &mut self.spectrum, &mut self.scratch);
        if done.is_err() {
            // Cannot happen, the buffers were made for this transform. Silence is harmless.
            self.spectrum.fill(Complex32::default());
        }
        for bin in &mut self.spectrum {
            *bin *= 1.0 / CYCLE_LEN as f32;
        }
        self.writer
            .write(&self.spectrum, &mut self.table, self.newest);
    }
}

/// Converts a phase (1 is one cycle) to the form the tables are read with.
fn to_phase(p: f32) -> u32 {
    (f64::from(p).rem_euclid(1.0) * 4_294_967_296.0) as u32
}

/// Fills `out` with one cycle of oscillator `which` as it sounds at `position`, for display.
/// FM is shown for the first cycle after the start of a note.
pub fn draw_oscillator(
    tables: &Tables,
    oscillators: &[OscillatorSettings; OSCILLATOR_COUNT],
    which: usize,
    position: f32,
    out: &mut [f32],
) {
    out.fill(0.0);
    let which = which.min(OSCILLATOR_COUNT - 1);
    let modulator = MODULATORS[which];
    let (own, other) = (&oscillators[which], &oscillators[modulator]);
    let Some(table) = tables.get(tables.choose(which, own)) else {
        return;
    };
    let (view, frame) = displayed(table, position);
    let modulator = tables
        .get(tables.choose(modulator, other))
        .filter(|_| own.warp == WarpMode::Fm)
        .map(|t| displayed(t, other.position));
    let ratio = (other.semitone_shift() - own.semitone_shift()) / 12.0;
    let ratio = ratio.exp2();
    let len = out.len().max(1) as f32;
    for (i, o) in out.iter_mut().enumerate() {
        let mut p = i as f32 / len;
        if let Some((view, frame)) = &modulator {
            let at = other.warp.map((p * ratio).fract(), other.warp_amount);
            p += fm_depth(own.warp_amount) * view.read(to_phase(at), *frame);
        } else {
            p = own.warp.map(p, own.warp_amount);
        }
        *o = view.read(to_phase(p), frame);
    }
}

fn displayed(table: &Wavetable, position: f32) -> (TableView<'_>, f32) {
    let view = table.view(0.0);
    let frame = view.frame_position(position);
    (view, frame)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::factory_library;

    fn modes() -> impl Iterator<Item = WarpMode> {
        (0..WARP_MODES.len()).map(WarpMode::from_index)
    }

    #[test]
    fn every_mode_changes_nothing_at_zero_and_stays_inside_the_cycle() {
        for mode in modes() {
            for i in 0..1000 {
                let p = i as f32 / 1000.0;
                assert!((mode.map(p, 0.0) - p).abs() < 1.0e-5, "{mode:?} {p}");
                for amount in [0.3, 1.0] {
                    let q = mode.map(p, amount);
                    assert!((0.0..=1.0).contains(&q), "{mode:?} {p}: {q}");
                }
            }
        }
    }

    #[test]
    fn a_reshaped_cycle_has_the_shape_of_the_display() {
        let tables = Tables::new(factory_library());
        for mode in modes().filter(|m| m.reshapes_cycle()) {
            let mut s = OscillatorSettings::plain(0);
            s.warp = mode;
            s.warp_amount = 0.4;
            let mut warped = WarpedCycle::new();
            let at = warped.advance(&tables, TableRef::BuiltIn(0), &s, 32, 48_000.0, true, true);
            assert_eq!(at.from, at.to);
            let (mut heard, mut shown) = ([0.0; 512], [0.0; 512]);
            warped.table().draw_cycle(at.to, &mut heard);
            draw_oscillator(&tables, &[s; 3], 0, s.position, &mut shown);
            // The played cycle has no constant offset.
            let mean = shown.iter().sum::<f32>() / 512.0;
            let error = heard
                .iter()
                .zip(&shown)
                .map(|(h, s)| (h - (s - mean)).powi(2))
                .sum::<f32>()
                / 512.0;
            assert!(error.sqrt() < 0.03, "{mode:?}: {}", error.sqrt());
        }
    }

    #[test]
    fn a_moving_knob_blends_from_cycle_to_cycle_without_a_jump() {
        let tables = Tables::new(factory_library());
        let mut s = OscillatorSettings::plain(0);
        s.warp = WarpMode::Pwm;
        let mut warped = WarpedCycle::new();
        let mut last = warped
            .advance(&tables, TableRef::BuiltIn(0), &s, 32, 48_000.0, true, true)
            .to;
        for i in 0..200 {
            s.warp_amount = i as f32 / 200.0;
            let ramp = warped.advance(&tables, TableRef::BuiltIn(0), &s, 32, 48_000.0, false, true);
            assert!((ramp.from - last).abs() < 1.0e-5);
            last = ramp.to;
        }
    }

    #[test]
    fn only_a_mode_that_was_off_starts_at_once() {
        let tables = Tables::new(factory_library());
        let mut s = OscillatorSettings::plain(0);
        let mut warped = WarpedCycle::new();
        warped.advance(&tables, TableRef::BuiltIn(0), &s, 32, 48_000.0, true, true);
        s.warp = WarpMode::Pwm;
        // Even when it is not its turn: the old cycle would be silence.
        let first = warped.advance(
            &tables,
            TableRef::BuiltIn(0),
            &s,
            32,
            48_000.0,
            false,
            false,
        );
        assert_eq!(first.from, first.to);
        assert_eq!(first.to, warped.newest as f32);

        s.warp_amount = 0.5;
        let waiting = warped.advance(
            &tables,
            TableRef::BuiltIn(0),
            &s,
            32,
            48_000.0,
            false,
            false,
        );
        assert_eq!(waiting, first);
        let moving = warped.advance(&tables, TableRef::BuiltIn(0), &s, 32, 48_000.0, false, true);
        assert_ne!(moving.from, moving.to);
    }
}
