//! ADSR envelope.

/// Times and sustain level of an envelope.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EnvelopeSettings {
    /// Seconds from silence to full level (linear).
    pub attack: f32,
    /// Seconds until the way to the sustain level is practically done (exponential).
    pub decay: f32,
    /// Level while the key is held, 0 to 1.
    pub sustain: f32,
    /// Seconds from full level to silence after the key is released (exponential).
    pub release: f32,
}

/// Decay and release times are times to fall by 60 dB, which is this many time constants.
const TIME_CONSTANTS_FOR_60_DB: f32 = 6.908;
/// Level (-80 dB) at which a released note counts as finished.
const SILENCE: f32 = 1.0e-4;
/// Closer than this to the sustain level counts as arrived.
const CLOSE_ENOUGH: f32 = 1.0e-6;
/// Shorter times would click.
const SHORTEST_SECONDS: f32 = 0.001;

/// Per-sample rates computed from [`EnvelopeSettings`] once per block.
#[derive(Debug, Clone, Copy)]
pub struct EnvelopeRates {
    attack_step: f32,
    decay: f32,
    sustain: f32,
    release: f32,
}

impl EnvelopeRates {
    /// Converts times to per-sample rates.
    pub fn new(s: &EnvelopeSettings, sample_rate: f32) -> Self {
        let fall = |seconds: f32| {
            let samples = seconds.max(SHORTEST_SECONDS) * sample_rate;
            1.0 - (-TIME_CONSTANTS_FOR_60_DB / samples).exp()
        };
        Self {
            attack_step: 1.0 / (s.attack.max(SHORTEST_SECONDS) * sample_rate),
            decay: fall(s.decay),
            sustain: s.sustain.clamp(0.0, 1.0),
            release: fall(s.release),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Stage {
    #[default]
    Idle,
    Attack,
    /// Decay, then sustain: the level just keeps approaching the sustain level.
    Decay,
    Release,
}

/// One running envelope.
#[derive(Debug, Clone, Copy, Default)]
pub struct Envelope {
    stage: Stage,
    level: f32,
}

impl Envelope {
    /// Starts the attack from the current level, so a retriggered note does not click.
    pub fn press(&mut self) {
        self.stage = Stage::Attack;
    }

    /// Starts the release (no effect on a finished envelope).
    pub fn release(&mut self) {
        if self.stage != Stage::Idle {
            self.stage = Stage::Release;
        }
    }

    /// False once the note has faded out.
    pub fn is_active(&self) -> bool {
        self.stage != Stage::Idle
    }

    /// True after the key was released, until the note has faded out.
    pub fn is_releasing(&self) -> bool {
        self.stage == Stage::Release
    }

    /// Current level, 0 to 1.
    pub fn level(&self) -> f32 {
        self.level
    }

    /// Advances one sample and returns the level.
    #[inline]
    pub fn next(&mut self, rates: &EnvelopeRates) -> f32 {
        match self.stage {
            Stage::Idle => {}
            Stage::Attack => {
                self.level += rates.attack_step;
                if self.level >= 1.0 {
                    self.level = 1.0;
                    self.stage = Stage::Decay;
                }
            }
            Stage::Decay => {
                let distance = rates.sustain - self.level;
                // Arriving exactly keeps denormal numbers away, which are slow.
                self.level = if distance.abs() < CLOSE_ENOUGH {
                    rates.sustain
                } else {
                    self.level + distance * rates.decay
                };
            }
            Stage::Release => {
                self.level -= self.level * rates.release;
                if self.level < SILENCE {
                    *self = Self::default();
                }
            }
        }
        self.level
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: f32 = 48_000.0;

    fn rates() -> EnvelopeRates {
        EnvelopeRates::new(
            &EnvelopeSettings {
                attack: 0.01,
                decay: 0.1,
                sustain: 0.5,
                release: 0.2,
            },
            RATE,
        )
    }

    fn run(e: &mut Envelope, seconds: f32) -> f32 {
        let r = rates();
        for _ in 0..(seconds * RATE) as usize {
            e.next(&r);
        }
        e.level()
    }

    #[test]
    fn stages_take_the_time_they_are_set_to() {
        let mut e = Envelope::default();
        e.press();
        assert!((run(&mut e, 0.005) - 0.5).abs() < 0.01);
        assert!(run(&mut e, 0.0052) > 0.98);
        assert!((run(&mut e, 0.1) - 0.5).abs() < 0.002);
        e.release();
        // 60 dB below the sustain level after the release time, silent soon after.
        assert!(run(&mut e, 0.2) < 0.0006);
        run(&mut e, 0.1);
        assert!(!e.is_active());
        assert_eq!(e.level(), 0.0);
    }

    #[test]
    fn retriggering_continues_from_the_current_level() {
        let mut e = Envelope::default();
        e.press();
        let before = run(&mut e, 0.2);
        e.press();
        assert!((e.next(&rates()) - before).abs() < 0.01);
    }

    #[test]
    fn releasing_a_finished_envelope_does_nothing() {
        let mut e = Envelope::default();
        e.release();
        assert!(!e.is_active());
    }

    #[test]
    fn a_held_note_without_sustain_reaches_exact_silence() {
        let settings = EnvelopeSettings {
            attack: 0.01,
            decay: 0.1,
            sustain: 0.0,
            release: 0.2,
        };
        let r = EnvelopeRates::new(&settings, RATE);
        let mut e = Envelope::default();
        e.press();
        for _ in 0..(0.5 * RATE) as usize {
            e.next(&r);
        }
        assert_eq!(e.level(), 0.0);
        assert!(e.is_active(), "the key is still held");
    }

    #[test]
    fn times_of_zero_are_safe() {
        let zero = EnvelopeSettings {
            attack: 0.0,
            decay: 0.0,
            sustain: 0.0,
            release: 0.0,
        };
        let r = EnvelopeRates::new(&zero, RATE);
        let mut e = Envelope::default();
        e.press();
        for _ in 0..1000 {
            assert!(e.next(&r).is_finite());
        }
    }
}
