//! Pitch bend and vibrato, which move all notes together.

use crate::smoothing::Smoother;

/// Vibrato waves per second.
const VIBRATO_HZ: f32 = 5.5;
/// How far the vibrato goes up and down with the mod wheel all the way up.
const VIBRATO_CENTS: f32 = 50.0;

/// Follows pitch bend and mod wheel without steps.
#[derive(Debug, Clone, Copy, Default)]
pub struct PitchControl {
    bend: Smoother,
    vibrato: Smoother,
    /// Place in the vibrato wave, 0 to 1.
    phase: f32,
}

impl PitchControl {
    /// The factor for all pitches in the next `len` samples. `bend` is in cents, `wheel` from
    /// 0 to 1; `coefficient` is how far to move towards them (1 = jump).
    pub fn next_block(
        &mut self,
        bend: f32,
        wheel: f32,
        len: usize,
        sample_rate: f32,
        coefficient: f32,
    ) -> f32 {
        let bend = self.bend.follow(bend, coefficient);
        let depth = self.vibrato.follow(wheel * VIBRATO_CENTS, coefficient);
        if depth == 0.0 {
            // The next vibrato starts at the played pitch.
            self.phase = 0.0;
        } else {
            self.phase = (self.phase + len as f32 * VIBRATO_HZ / sample_rate).fract();
        }
        let vibrato = depth * (self.phase * std::f32::consts::TAU).sin();
        ((bend + vibrato) / 1200.0).exp2()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: f32 = 48_000.0;

    #[test]
    fn at_rest_the_pitch_is_exactly_the_played_one() {
        let mut p = PitchControl::default();
        p.next_block(200.0, 1.0, 32, RATE, 1.0);
        for _ in 0..2_000 {
            p.next_block(0.0, 0.0, 32, RATE, 0.1);
        }
        assert_eq!(p.next_block(0.0, 0.0, 32, RATE, 0.1), 1.0);
    }

    #[test]
    fn the_wheel_makes_a_vibrato_of_half_a_semitone() {
        let mut p = PitchControl::default();
        let cents: Vec<f32> = (0..1_500)
            .map(|_| 1200.0 * p.next_block(0.0, 1.0, 32, RATE, 1.0).log2())
            .collect();
        let highest = cents.iter().fold(0.0_f32, |m, c| m.max(*c));
        let lowest = cents.iter().fold(0.0_f32, |m, c| m.min(*c));
        assert!((highest - 50.0).abs() < 0.5 && (lowest + 50.0).abs() < 0.5);
        // One second of 5.5 waves goes upwards through zero five times after the start.
        let waves = cents.windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0);
        assert_eq!(waves.count(), 5);
    }
}
