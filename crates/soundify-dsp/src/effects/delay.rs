//! Echoes, with own times left and right.

use super::parts::{blend, DelayLine, Filter, FilterShape, Frame, Glide, Time, FLAT};
use super::{Effect, EffectSettings};
use crate::oscillator::StereoBlock;

/// Longest echo in seconds.
pub const LONGEST: f32 = 4.0;
/// A little below 1, so that echoes always die away.
const MOST_FEEDBACK: f32 = 0.98;
/// Half the width of the echo filter at the end of the knob, in octaves.
const MOST_WIDTH: f32 = 7.0;
/// Names of the modes. The order is part of saved sounds: never reorder.
pub const DELAY_MODES: [&str; 2] = ["Stereo", "Ping-Pong"];

/// Settings of the delay.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DelaySettings {
    /// Index into [`DELAY_MODES`]; the last one for unknown ones.
    pub mode: usize,
    /// The times follow the tempo.
    pub synced: bool,
    /// Left and right in seconds, if not.
    pub seconds: Frame,
    /// Left and right in quarter notes, if so.
    pub beats: Frame,
    /// Loudness of an echo against the one before, 0 to 1.
    pub feedback: f32,
    /// Centre of the tones that the echoes keep, in Hertz.
    pub frequency: f32,
    /// How many tones around it they keep, 0 to 1 (all).
    pub width: f32,
    /// Share of the echoes, 0 to 1.
    pub mix: f32,
}

impl DelaySettings {
    /// Time in seconds. If there is not enough room for it, half of it, and so on, which
    /// still fits the beat.
    pub(super) fn time(&self, side: usize, tempo: f32) -> f32 {
        if !self.synced {
            return self.seconds[side].clamp(0.0, LONGEST);
        }
        let mut seconds = self.beats[side].clamp(0.0, 64.0) * 60.0 / tempo.max(1.0);
        while seconds > LONGEST {
            seconds *= 0.5;
        }
        seconds
    }
}

/// The effect.
#[derive(Debug, Clone)]
pub struct Delay {
    line: DelayLine<2>,
    times: [Glide; 2],
    /// 0 for stereo, 1 for ping-pong.
    crossed: Glide,
    feedback: Glide,
    low_cut: Filter,
    high_cut: Filter,
    mix: Glide,
}

impl Delay {
    pub fn new(sample_rate: f32) -> Self {
        Self {
            line: DelayLine::new(LONGEST, sample_rate),
            times: Default::default(),
            crossed: Glide::default(),
            feedback: Glide::default(),
            low_cut: Filter::default(),
            high_cut: Filter::default(),
            mix: Glide::default(),
        }
    }
}

impl Effect for Delay {
    fn process(&mut self, settings: &EffectSettings, block: &mut StereoBlock, time: &Time) {
        let s = &settings.delay;
        // A new time is reached slowly, like on a tape machine: the pitch bends meanwhile.
        let tape = time.slowly(0.1);
        for (side, glide) in self.times.iter_mut().enumerate() {
            glide.follow(s.time(side, time.tempo) * time.sample_rate, &tape);
        }
        self.crossed
            .follow(if s.mode == 0 { 0.0 } else { 1.0 }, time);
        self.feedback.follow(s.feedback * MOST_FEEDBACK, time);
        self.mix.follow(s.mix, time);
        let reach = (0.3 + s.width * (MOST_WIDTH - 0.3)).exp2();
        let rate = time.sample_rate;
        let low_cut = (s.frequency / reach).max(5.0);
        self.low_cut
            .follow(&FilterShape::high_pass(low_cut, FLAT, rate), time);
        self.high_cut.follow(
            &FilterShape::low_pass(s.frequency * reach, FLAT, rate),
            time,
        );

        let [left, right] = block;
        for (l, r) in left.iter_mut().zip(right).take(time.len) {
            // The newest sample in the line is one old already.
            let [a, b] = self.times.each_mut().map(|t| t.next() - 1.0);
            let echo = [self.line.read(a, 0), self.line.read(b, 1)];
            let echo = self.high_cut.run(self.low_cut.run(echo));
            let (feedback, crossed) = (self.feedback.next(), self.crossed.next());
            // Ping-pong: everything starts on the left, goes to the right and comes back.
            let middle = 0.5 * (*l + *r);
            self.line.push([
                blend(
                    *l + feedback * echo[0],
                    middle + feedback * echo[1],
                    crossed,
                ),
                blend(*r + feedback * echo[1], echo[0], crossed),
            ]);
            let mix = self.mix.next();
            *l = blend(*l, echo[0], mix);
            *r = blend(*r, echo[1], mix);
        }
    }

    fn clear(&mut self) {
        self.line.clear();
        self.low_cut.clear();
        self.high_cut.clear();
    }
}
