//! Envelope: delay, attack, hold, decay, sustain, release.

/// Times and sustain level of an envelope.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct EnvelopeSettings {
    /// Seconds until the attack begins.
    pub delay: f32,
    /// Seconds from silence to full level.
    pub attack: f32,
    /// Way of the attack: 0 is straight, up to 1 starts slowly, down to -1 starts fast.
    pub curve: f32,
    /// Seconds at full level.
    pub hold: f32,
    /// Seconds until the way to the sustain level is practically done (exponential).
    pub decay: f32,
    /// Level while the key is held, 0 to 1.
    pub sustain: f32,
    /// Seconds from full level to silence after the key is released (exponential).
    pub release: f32,
}

impl EnvelopeSettings {
    /// Level of an attack from silence after a part of its time, for pictures.
    pub fn attack_level(&self, part: f32) -> f32 {
        bent(part.clamp(0.0, 1.0), self.curve.clamp(-1.0, 1.0))
    }
}

/// Decay and release times are times to fall by 60 dB, which is this many time constants.
const TIME_CONSTANTS_FOR_60_DB: f32 = 6.908;
/// Level (-80 dB) at which a released note counts as finished.
const SILENCE: f32 = 1.0e-4;
/// Time constant of the fade before a delay.
const FADE_SECONDS: f32 = 0.005;
/// Closer than this to the sustain level counts as arrived.
const CLOSE_ENOUGH: f32 = 1.0e-6;
/// Shorter times would click.
const SHORTEST_SECONDS: f32 = 0.001;

/// Per-sample rates computed from [`EnvelopeSettings`] once per block.
#[derive(Debug, Clone, Copy)]
pub struct EnvelopeRates {
    /// Samples.
    delay: f32,
    hold: f32,
    curve: f32,
    /// What is left per sample of a level from before while the delay runs.
    fade: f32,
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
            delay: s.delay.max(0.0) * sample_rate,
            hold: s.hold.max(0.0) * sample_rate,
            curve: s.curve.clamp(-1.0, 1.0),
            fade: (-1.0 / (FADE_SECONDS * sample_rate)).exp(),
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
    Delay,
    Attack,
    Hold,
    /// Decay, then sustain: the level just keeps approaching the sustain level.
    Decay,
    Release,
}

/// One running envelope.
#[derive(Debug, Clone, Copy, Default)]
pub struct Envelope {
    stage: Stage,
    level: f32,
    /// Samples since the delay or the hold began.
    waited: f32,
    /// Way through the attack, 0 to 1, and its curve. The curve stays for the whole attack,
    /// or turning its knob would click.
    progress: f32,
    curve: f32,
}

/// A way from 0 to 1 that starts slowly (bend above 0) or fast (below 0), up to 1 and -1.
pub(crate) fn bent(t: f32, bend: f32) -> f32 {
    if bend == 0.0 {
        t
    } else if bend > 0.0 {
        t.powf(STRONGEST.powf(bend))
    } else {
        1.0 - (1.0 - t).powf(STRONGEST.powf(-bend))
    }
}

/// Where [`bent`] reaches `level`.
// Inlined, the compiler computes the powers for every sample, also where nobody needs them.
#[inline(never)]
fn unbent(level: f32, bend: f32) -> f32 {
    if bend == 0.0 {
        level
    } else if bend > 0.0 {
        level.powf(STRONGEST.powf(-bend))
    } else {
        1.0 - (1.0 - level).powf(STRONGEST.powf(bend))
    }
}

/// Exponent of the strongest curve.
const STRONGEST: f32 = 8.0;

impl Envelope {
    /// Starts the attack from the current level, so a retriggered note does not click.
    pub fn press(&mut self) {
        self.stage = Stage::Delay;
        self.waited = 0.0;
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
            Stage::Delay if self.waited < rates.delay => {
                self.waited += 1.0;
                // A voice that sounded before must not go on until the attack.
                self.level *= rates.fade;
                if self.level < SILENCE {
                    self.level = 0.0;
                }
            }
            Stage::Delay => {
                self.stage = Stage::Attack;
                self.curve = rates.curve;
                self.progress = unbent(self.level.clamp(0.0, 1.0), self.curve);
                return self.next(rates);
            }
            Stage::Attack => {
                self.progress += rates.attack_step;
                self.level = bent(self.progress.min(1.0), self.curve);
                if self.progress >= 1.0 {
                    self.level = 1.0;
                    self.waited = 0.0;
                    self.stage = Stage::Hold;
                }
            }
            Stage::Hold if self.waited < rates.hold => self.waited += 1.0,
            Stage::Hold => {
                self.stage = Stage::Decay;
                return self.next(rates);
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
                ..EnvelopeSettings::default()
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
    fn delay_hold_and_curve_shape_the_beginning() {
        let settings = EnvelopeSettings {
            delay: 0.1,
            attack: 0.1,
            curve: 0.5,
            hold: 0.1,
            decay: 0.01,
            sustain: 0.0,
            release: 0.1,
        };
        let r = EnvelopeRates::new(&settings, RATE);
        let mut e = Envelope::default();
        e.press();
        let levels: Vec<f32> = (0..(0.5 * RATE) as usize).map(|_| e.next(&r)).collect();
        let at = |seconds: f32| levels[(seconds * RATE) as usize];
        assert_eq!(at(0.099), 0.0);
        assert!(at(0.15) > 0.1 && at(0.15) < 0.2, "{}", at(0.15));
        assert_eq!((at(0.2005), at(0.299)), (1.0, 1.0));
        assert!(at(0.32) < 0.01);
        // Released before it began: nothing sounds.
        let mut e = Envelope::default();
        e.press();
        e.next(&r);
        e.release();
        assert_eq!(e.next(&r), 0.0);
        assert!(!e.is_active());
    }

    #[test]
    fn a_voice_played_again_is_silent_during_the_delay() {
        let settings = EnvelopeSettings {
            delay: 0.5,
            sustain: 1.0,
            release: 5.0,
            ..EnvelopeSettings::default()
        };
        let r = EnvelopeRates::new(&settings, RATE);
        let mut e = Envelope::default();
        e.press();
        (0..RATE as usize).for_each(|_| {
            e.next(&r);
        });
        assert_eq!(e.level(), 1.0);
        e.press();
        let mut before = e.level();
        for i in 0..(0.4 * RATE) as usize {
            let level = e.next(&r);
            assert!(before - level < 0.01, "no click");
            assert!(i < (0.05 * RATE) as usize || level < 1.0e-4, "{level}");
            before = level;
        }
        assert!(e.is_active());
        (0..RATE as usize).for_each(|_| {
            e.next(&r);
        });
        assert_eq!(e.level(), 1.0);
    }

    #[test]
    fn a_curved_attack_starts_at_the_current_level() {
        for curve in [-1.0, -0.3, 0.6, 1.0] {
            let settings = EnvelopeSettings {
                attack: 0.05,
                curve,
                decay: 0.1,
                sustain: 0.4,
                ..EnvelopeSettings::default()
            };
            let r = EnvelopeRates::new(&settings, RATE);
            let mut e = Envelope::default();
            e.press();
            let mut before = 0.0;
            for i in 0..RATE as usize {
                if i % 7_001 == 7_000 {
                    e.press();
                }
                let level = e.next(&r);
                // At most the steepest part of the strongest curve.
                assert!(
                    (level - before).abs() < 0.0035,
                    "{curve}: {before} to {level}"
                );
                before = level;
            }
        }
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
            ..EnvelopeSettings::default()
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
            ..EnvelopeSettings::default()
        };
        let r = EnvelopeRates::new(&zero, RATE);
        let mut e = Envelope::default();
        e.press();
        for _ in 0..1000 {
            assert!(e.next(&r).is_finite());
        }
    }
}
