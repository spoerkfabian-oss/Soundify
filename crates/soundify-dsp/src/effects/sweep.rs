//! Flanger and chorus: the sound with a copy whose short delay moves up and down.

use super::parts::{
    blend, sine, tamed, DelayLine, Filter, FilterShape, Glide, Phase, Speed, Time, FLAT,
};
use super::{Effect, EffectSettings};
use crate::oscillator::StereoBlock;

/// Shortest delay of the flanger, and how far it moves at most, in seconds.
const FLANGER: (f32, f32) = (0.0003, 0.009);
/// Longest delay of the chorus and its largest movement in seconds.
const CHORUS_LONGEST: f32 = 0.03;
const CHORUS_SWING: f32 = 0.01;
/// Feedback at the end of the knob.
const MOST_FEEDBACK: f32 = 0.95;

/// Settings of the flanger.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FlangerSettings {
    /// Speed of the movement.
    pub speed: Speed,
    /// Its width, 0 to 1.
    pub depth: f32,
    /// How much of the copy goes in again, 0 to 1.
    pub feedback: f32,
    /// How far the right side runs ahead, 0 to 1 (half a round).
    pub phase: f32,
    /// Share of the copy, 0 to 1.
    pub mix: f32,
}

/// Settings of the chorus.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ChorusSettings {
    /// Speed of the movement.
    pub speed: Speed,
    /// Shortest delay in seconds.
    pub delay: f32,
    /// Width of the movement, 0 to 1.
    pub depth: f32,
    /// How much of the copy goes in again, 0 to 1.
    pub feedback: f32,
    /// Tones above this many Hertz are softer in the copy.
    pub high_cut: f32,
    /// Share of the copy, 0 to 1.
    pub mix: f32,
}

/// Which of the two it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Flanger,
    Chorus,
}

/// The effect.
#[derive(Debug, Clone)]
pub struct Sweep {
    kind: Kind,
    line: DelayLine<2>,
    phase: Phase,
    base: Glide,
    swing: Glide,
    ahead: Glide,
    waves: [Glide; 2],
    feedback: Glide,
    tone: Filter,
    mix: Glide,
}

impl Sweep {
    pub fn new(kind: Kind, sample_rate: f32) -> Self {
        let longest = match kind {
            Kind::Flanger => FLANGER.0 + FLANGER.1,
            Kind::Chorus => CHORUS_LONGEST + CHORUS_SWING,
        };
        Self {
            kind,
            line: DelayLine::new(longest + 0.001, sample_rate),
            phase: Phase::default(),
            base: Glide::default(),
            swing: Glide::default(),
            ahead: Glide::default(),
            waves: Default::default(),
            feedback: Glide::default(),
            tone: Filter::default(),
            mix: Glide::default(),
        }
    }
}

impl Effect for Sweep {
    fn process(&mut self, settings: &EffectSettings, block: &mut StereoBlock, time: &Time) {
        // The chorus has its sides a quarter of a round apart.
        let ChorusSettings {
            speed,
            delay,
            depth,
            feedback,
            high_cut,
            mix,
        } = match self.kind {
            Kind::Chorus => ChorusSettings {
                delay: settings.chorus.delay.min(CHORUS_LONGEST),
                depth: settings.chorus.depth * CHORUS_SWING,
                ..settings.chorus
            },
            Kind::Flanger => {
                let s = &settings.flanger;
                ChorusSettings {
                    speed: s.speed,
                    delay: FLANGER.0,
                    depth: s.depth * FLANGER.1,
                    feedback: s.feedback,
                    high_cut: f32::INFINITY,
                    mix: s.mix,
                }
            }
        };
        let ahead = match self.kind {
            Kind::Chorus => 0.25,
            Kind::Flanger => 0.5 * settings.flanger.phase,
        };
        let slow = time.slowly(0.05);
        self.base.follow(delay * time.sample_rate, &slow);
        self.swing.follow(depth * time.sample_rate, &slow);
        self.ahead.follow(ahead, &slow);
        let phase = self.phase.advance(&speed, time);
        let ahead = [0.0, self.ahead.now()];
        for (wave, ahead) in self.waves.iter_mut().zip(ahead) {
            wave.aim(0.5 + 0.5 * sine(phase + ahead), time);
        }
        self.ahead.next_block(time);
        self.feedback.follow(feedback * MOST_FEEDBACK, time);
        self.mix.follow(mix, time);
        let has_tone = high_cut.is_finite();
        if has_tone {
            let shape = FilterShape::low_pass(high_cut, FLAT, time.sample_rate);
            self.tone.follow(&shape, time);
        }

        let [left, right] = block;
        for (l, r) in left.iter_mut().zip(right).take(time.len) {
            let (base, swing) = (self.base.next(), self.swing.next());
            let [a, b] = self.waves.each_mut().map(|w| base + swing * w.next());
            let mut wet = [self.line.read(a, 0), self.line.read(b, 1)];
            if has_tone {
                wet = self.tone.run(wet);
            }
            let feedback = self.feedback.next();
            self.line
                .push([*l + feedback * wet[0], *r + feedback * wet[1]]);
            let (mix, gain) = (self.mix.next(), tamed(feedback));
            *l = blend(*l, gain * wet[0], mix);
            *r = blend(*r, gain * wet[1], mix);
        }
    }

    fn clear(&mut self) {
        self.line.clear();
        self.tone.clear();
    }
}
