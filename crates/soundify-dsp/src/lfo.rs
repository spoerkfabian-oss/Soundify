//! How LFOs run: their time, random values and chaos.

use crate::modulation::{LfoKind, LfoSettings};

/// Seed of the random values of LFOs that run the same for all notes.
pub const FREE_SEED: u32 = 0x5EED;

/// A random number that only depends on the three numbers. So the same place of a
/// song always gives the same values.
pub fn random(seed: u32, stream: u32, round: u32) -> u32 {
    // The mixing steps of MurmurHash3.
    let mut x = seed
        .wrapping_mul(0x9E37_79B1)
        .wrapping_add(stream.wrapping_mul(0x85EB_CA77))
        .wrapping_add(round.wrapping_mul(0xC2B2_AE3D));
    for factor in [0x85EB_CA6B, 0xC2B2_AE35] {
        x = (x ^ x >> 15).wrapping_mul(factor);
    }
    x ^ x >> 16
}

fn unit(random: u32) -> f32 {
    // 24 bits fit exactly.
    (random >> 8) as f32 / 16_777_215.0
}

/// Where an LFO stands.
#[derive(Debug, Clone, Copy)]
pub struct LfoRun {
    /// Time in the current round, 0 to 1.
    pub phase: f32,
    /// Rounds before this one.
    round: u32,
    chaos: Lorenz,
}

impl Default for LfoRun {
    fn default() -> Self {
        Self::new(FREE_SEED)
    }
}

impl LfoRun {
    /// At its beginning. The seed only matters for chaos.
    pub fn new(seed: u32) -> Self {
        Self {
            phase: 0.0,
            round: 0,
            chaos: Lorenz::new(unit(random(seed, 1, 0))),
        }
    }

    /// Goes to a time in rounds. Chaos has no place in time and just runs on.
    pub fn go_to(&mut self, rounds: f64) {
        self.phase = rounds.rem_euclid(1.0) as f32;
        self.round = rounds.floor() as i64 as u32;
    }

    /// Goes on by a part of a round. `once` stops at the end of the first one.
    pub fn advance(&mut self, lfo: &LfoSettings, rounds: f32, once: bool) {
        let next = self.phase + rounds;
        let left = 1.0 - self.phase;
        if once {
            self.phase = next.min(1.0);
        } else {
            self.phase = next.fract();
            self.round = self.round.wrapping_add(next as u32);
        }
        if lfo.kind == LfoKind::Chaos {
            self.chaos
                .advance(if once { rounds.min(left) } else { rounds });
        }
    }

    /// What it gives now, 0 to 1. `seed` belongs to this LFO of this note.
    pub fn value(&self, lfo: &LfoSettings, seed: u32) -> f32 {
        let value = |round: u32| unit(random(seed, 0, round));
        match lfo.kind {
            LfoKind::Shape => lfo.shape.value(self.phase),
            LfoKind::Random => value(self.round),
            LfoKind::SmoothRandom => {
                let (from, to) = (value(self.round), value(self.round.wrapping_add(1)));
                let t = self.phase * self.phase * (3.0 - 2.0 * self.phase);
                from + (to - from) * t
            }
            LfoKind::Chaos => self.chaos.value(),
        }
    }
}

/// The Lorenz attractor with its usual constants.
#[derive(Debug, Clone, Copy)]
struct Lorenz([f32; 3]);

impl Lorenz {
    /// `start` from 0 to 1 gives different ways.
    fn new(start: f32) -> Self {
        Self([1.0 + 8.0 * start, 1.0, 20.0])
    }

    /// One swing takes about one round.
    fn advance(&mut self, rounds: f32) {
        const SWING: f32 = 0.7;
        const STEP: f32 = 0.005;
        /// Only reached by speeds that no knob offers.
        const MOST_STEPS: f32 = 64.0;
        let way = (SWING * rounds).clamp(0.0, STEP * MOST_STEPS);
        let steps = (way / STEP).ceil();
        for _ in 0..steps as usize {
            let step = way / steps;
            let [x, y, z] = self.0;
            self.0 = [
                x + step * 10.0 * (y - x),
                y + step * (x * (28.0 - z) - y),
                z + step * (x * y - 8.0 / 3.0 * z),
            ];
        }
    }

    fn value(&self) -> f32 {
        /// It stays within this distance from the middle.
        const REACH: f32 = 20.0;
        (0.5 + 0.5 * self.0[0] / REACH).clamp(0.0, 1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lfo(kind: LfoKind) -> LfoSettings {
        LfoSettings {
            kind,
            ..LfoSettings::default()
        }
    }

    /// Values over some rounds in small steps.
    fn run(kind: LfoKind, seed: u32, rounds: usize) -> Vec<f32> {
        let lfo = lfo(kind);
        let mut run = LfoRun::new(seed);
        (0..rounds * 100)
            .map(|_| {
                let value = run.value(&lfo, seed);
                run.advance(&lfo, 0.01, false);
                value
            })
            .collect()
    }

    fn spread(values: &[f32]) -> f32 {
        let mean = values.iter().sum::<f32>() / values.len() as f32;
        let squares: f32 = values.iter().map(|v| (v - mean) * (v - mean)).sum();
        (squares / values.len() as f32).sqrt()
    }

    #[test]
    fn random_kinds_use_the_whole_way_and_differ_between_notes() {
        for kind in [LfoKind::Random, LfoKind::SmoothRandom, LfoKind::Chaos] {
            let (one, two) = (run(kind, 1, 500), run(kind, 2, 500));
            for values in [&one, &two] {
                assert!(values.iter().all(|v| (0.0..=1.0).contains(v)), "{kind:?}");
                let mean = values.iter().sum::<f32>() / values.len() as f32;
                assert!((mean - 0.5).abs() < 0.06, "{kind:?}: {mean}");
                assert!(spread(values) > 0.15, "{kind:?}: {}", spread(values));
            }
            let difference: Vec<f32> = one.iter().zip(&two).map(|(a, b)| a - b).collect();
            assert!(spread(&difference) > 0.15, "{kind:?}");
            assert_eq!(one, run(kind, 1, 500), "the same seed gives the same");
        }
    }

    #[test]
    fn random_stays_for_a_round_and_the_others_have_no_jumps() {
        let steps = run(LfoKind::Random, 3, 50);
        assert!(steps[1..99].iter().all(|v| *v == steps[0]));
        for (kind, most) in [(LfoKind::SmoothRandom, 0.02), (LfoKind::Chaos, 0.05)] {
            let values = run(kind, 3, 500);
            for w in values.windows(2) {
                assert!((w[1] - w[0]).abs() < most, "{kind:?}: {w:?}");
            }
        }
    }

    #[test]
    fn a_place_in_the_song_always_gives_the_same() {
        let settings = lfo(LfoKind::Random);
        let mut there = LfoRun::default();
        for _ in 0..725 {
            there.advance(&settings, 0.01, false);
        }
        let mut jumped = LfoRun::default();
        jumped.go_to(7.25);
        assert_eq!(there.value(&settings, 9), jumped.value(&settings, 9));
        assert!((there.phase - jumped.phase).abs() < 1.0e-3);
        jumped.go_to(-0.25);
        assert_eq!(jumped.phase, 0.75);
        jumped.go_to(1.0e300);
        assert!((0.0..=1.0).contains(&jumped.phase));
    }

    #[test]
    fn chaos_stops_after_one_round_if_asked() {
        let settings = lfo(LfoKind::Chaos);
        let mut run = LfoRun::new(5);
        let start = run.value(&settings, 0);
        (0..110).for_each(|_| run.advance(&settings, 0.01, true));
        let end = run.value(&settings, 0);
        assert_ne!(start, end);
        (0..100).for_each(|_| run.advance(&settings, 0.01, true));
        assert_eq!(run.value(&settings, 0), end);
    }

    #[test]
    fn chaos_survives_any_speed() {
        let settings = lfo(LfoKind::Chaos);
        let mut run = LfoRun::default();
        for i in 0..20_000 {
            run.advance(&settings, [0.0001, 0.3, 50.0][i % 3], i % 2 == 0);
            assert!((0.0..=1.0).contains(&run.value(&settings, 0)));
        }
    }
}
