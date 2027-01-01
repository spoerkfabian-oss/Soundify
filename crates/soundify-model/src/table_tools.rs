//! Tools of the wavetable editor that change several frames at once. Like every edit they
//! give a new table.

use std::ops::RangeInclusive;

use soundify_dsp::{cycle_of, spectrum_of};

use crate::formula::{Formula, Place};
use crate::own_table::{smooth, OwnTable, FRAME_LEN, MAX_FRAMES};

/// Changes every frame for itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameTool {
    /// Rounds off corners.
    Smooth,
    /// Brings the loudest sample to full level.
    Normalize,
    /// Plays the cycle backwards.
    Reverse,
    /// Turns it upside down.
    Invert,
    /// Turns it until its fundamental begins at 0, so that frames blend without holes.
    Align,
    /// Fades the ends to 0, so that the cycle has no jump there.
    FadeEnds,
}

impl FrameTool {
    /// All of them with the names and explanations for the menu.
    pub const ALL: [(Self, &'static str, &'static str); 6] = [
        (Self::Smooth, "Smooth", "Round off the corners"),
        (Self::Normalize, "Normalize", "As loud as possible"),
        (Self::Reverse, "Reverse", "Backwards"),
        (Self::Invert, "Invert", "Upside down"),
        (
            Self::Align,
            "Align",
            "Turn each frame so that they blend into each other without holes",
        ),
        (
            Self::FadeEnds,
            "Fade ends",
            "Take away the jump between end and start",
        ),
    ];

    fn apply(self, cycle: &[f32]) -> Vec<f32> {
        let len = cycle.len();
        match self {
            Self::Smooth => smooth(cycle),
            Self::Normalize => {
                let peak = cycle.iter().fold(0.0_f32, |p, s| p.max(s.abs()));
                let gain = if peak > 1.0e-6 { 1.0 / peak } else { 1.0 };
                cycle.iter().map(|s| s * gain).collect()
            }
            Self::Reverse => cycle.iter().rev().copied().collect(),
            Self::Invert => cycle.iter().map(|s| -s).collect(),
            Self::Align => {
                let (sine, cosine) = spectrum_of(cycle).first().copied().unwrap_or_default();
                if sine.hypot(cosine) < 1.0e-4 {
                    return cycle.to_vec();
                }
                // It begins so many cycles too late.
                let early = cosine.atan2(sine) / std::f32::consts::TAU;
                let shift = (-early * len as f32).round().rem_euclid(len as f32) as usize;
                (0..len).map(|i| cycle[(i + shift) % len]).collect()
            }
            Self::FadeEnds => {
                /// Samples of each fade.
                const FADE: usize = FRAME_LEN / 32;
                let gain = |i: usize| (i.min(len - 1 - i) as f32 / FADE as f32).min(1.0);
                cycle.iter().enumerate().map(|(i, s)| s * gain(i)).collect()
            }
        }
    }
}

/// How one frame turns into another.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Morph {
    /// One gets softer while the other gets louder.
    Crossfade,
    /// Every harmonic goes its own way in level and phase.
    Spectral,
}

/// The frames that lie between `a` and `b` if `b` comes `steps` places after `a`.
fn between(a: &[f32], b: &[f32], steps: usize, morph: Morph) -> Vec<Vec<f32>> {
    let spectra = (morph == Morph::Spectral).then(|| (spectrum_of(a), spectrum_of(b)));
    let parts = (1..steps).map(|i| i as f32 / steps as f32);
    parts
        .map(|part| match &spectra {
            None => {
                let both = a.iter().zip(b);
                both.map(|(a, b)| a + (b - a) * part).collect()
            }
            Some((a, b)) => {
                let both = a.iter().zip(b);
                let mixed: Vec<_> = both.map(|(a, b)| turn(*a, *b, part)).collect();
                cycle_of(&mixed, FRAME_LEN)
            }
        })
        .collect()
}

/// A harmonic on its way from `a` to `b`, by level and the shorter way of the phase.
fn turn(a: (f32, f32), b: (f32, f32), part: f32) -> (f32, f32) {
    use std::f32::consts::{PI, TAU};
    let (level_a, level_b) = (a.0.hypot(a.1), b.0.hypot(b.1));
    let (phase_a, phase_b) = (a.1.atan2(a.0), b.1.atan2(b.0));
    // A silent one has no phase of its own.
    let phase = if level_a < 1.0e-5 {
        phase_b
    } else if level_b < 1.0e-5 {
        phase_a
    } else {
        let way = (phase_b - phase_a + PI).rem_euclid(TAU) - PI;
        phase_a + way * part
    };
    let level = level_a + (level_b - level_a) * part;
    (level * phase.cos(), level * phase.sin())
}

impl OwnTable {
    /// The part of `range` that exists.
    fn existing(&self, range: &RangeInclusive<usize>) -> RangeInclusive<usize> {
        let last = self.frames().len() - 1;
        let end = (*range.end()).min(last);
        (*range.start()).min(end)..=end
    }

    /// The table with a tool applied to some frames.
    pub fn with_tool(&self, range: RangeInclusive<usize>, tool: FrameTool) -> Self {
        self.existing(&range).fold(self.clone(), |table, i| {
            let cycle = tool.apply(&table.frames()[i]);
            table.with_frame(i, &cycle)
        })
    }

    /// The table with some frames calculated: `y` runs from 0 to 1 through them. A frame that
    /// gets louder than full level is turned down; what is no number becomes silence.
    pub fn with_formula(&self, range: RangeInclusive<usize>, formula: &Formula) -> Self {
        let range = self.existing(&range);
        let (first, steps) = (*range.start(), (range.end() - range.start()).max(1));
        range.fold(self.clone(), |table, i| {
            let y = (i - first) as f32 / steps as f32;
            let cycle = calculated(formula, y, &table.frames()[i]);
            table.with_frame(i, &cycle)
        })
    }

    /// A table of `count` calculated frames.
    pub fn from_formula(name: &str, count: usize, formula: &Formula) -> Self {
        let count = count.clamp(1, MAX_FRAMES);
        let silent = Self::new(name, &vec![vec![0.0; FRAME_LEN]; count]);
        silent.with_formula(0..=count - 1, formula)
    }

    /// The table with some frames replaced by an even way from the first to the last of them.
    pub fn with_blend(&self, range: RangeInclusive<usize>, morph: Morph) -> Self {
        let range = self.existing(&range);
        self.with_way(*range.start(), *range.end(), morph)
    }

    /// The table with everything between two frames replaced. Each new frame is turned down on
    /// its own if it gets too loud, so the others keep their level.
    fn with_way(&self, first: usize, last: usize, morph: Morph) -> Self {
        let (a, b) = (&self.frames()[first], &self.frames()[last]);
        let new = between(a, b, last - first, morph);
        let places = first + 1..last;
        places.zip(new).fold(self.clone(), |table, (i, cycle)| {
            table.with_frame(i, &cycle)
        })
    }

    /// The table with new frames between the ones it has, `count` together. Those it has stay
    /// exactly as they are, spread as evenly as whole places allow.
    pub fn filled_up(&self, count: usize, morph: Morph) -> Self {
        let count = count.min(MAX_FRAMES);
        if count <= self.frames().len() {
            return self.clone();
        }
        // A single one is simply repeated.
        let steps = (self.frames().len() - 1).max(1);
        let place = |i: usize| (i * (count - 1) + steps / 2) / steps;
        let mut table = Self::new(self.name(), &vec![self.frames()[0].clone(); count]);
        for (i, frame) in self.frames().iter().enumerate() {
            table = table.with_frame(place(i), frame);
        }
        for i in 1..self.frames().len() {
            table = table.with_way(place(i - 1), place(i), morph);
        }
        table
    }

    /// The table without some frames. One always stays.
    pub fn without_range(&self, range: RangeInclusive<usize>) -> Self {
        let range = self.existing(&range);
        let count = range.end() - range.start() + 1;
        (0..count).fold(self.clone(), |table, _| table.without(*range.start()))
    }

    /// The table with some frames one place further back or forward. At the end nothing
    /// changes.
    pub fn with_moved(&self, range: RangeInclusive<usize>, forward: bool) -> Self {
        let range = self.existing(&range);
        let (first, last) = (*range.start(), *range.end());
        let mut frames = self.frames().to_vec();
        if forward && last + 1 < frames.len() {
            frames[first..=last + 1].rotate_right(1);
        } else if !forward && first > 0 {
            frames[first - 1..=last].rotate_left(1);
        }
        Self::new(self.name(), &frames)
    }
}

fn calculated(formula: &Formula, y: f32, before: &[f32]) -> Vec<f32> {
    // The same chance every time, so that undo and saving show the same.
    let mut chance = 0x9E37_79B9_u32;
    let samples = before.iter().enumerate().map(|(i, s)| {
        chance ^= chance << 13;
        chance ^= chance >> 17;
        chance ^= chance << 5;
        formula.at(Place {
            x: i as f32 / before.len() as f32,
            y,
            s: *s,
            noise: chance as f32 / u32::MAX as f32 * 2.0 - 1.0,
        })
    });
    samples.collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn formula(text: &str) -> Formula {
        Formula::read(text).unwrap()
    }

    fn near(a: &[f32], b: &[f32]) -> bool {
        a.iter().zip(b).all(|(a, b)| (a - b).abs() < 2.0e-3)
    }

    #[test]
    fn a_formula_draws_all_frames() {
        let table = OwnTable::from_formula("f", 3, &formula("sin(w) * y"));
        assert_eq!(table.frames().len(), 3);
        let quarter = |f: usize| table.frames()[f][FRAME_LEN / 4];
        for (frame, wanted) in [(0, 0.0), (1, 0.5), (2, 1.0)] {
            assert!((quarter(frame) - wanted).abs() < 1.0e-4);
        }
        // Only the chosen ones, from what was there; and nothing broken comes out.
        let turned = table.with_formula(2..=2, &formula("-s"));
        assert_eq!(turned.frames()[1], table.frames()[1]);
        assert!((turned.frames()[2][FRAME_LEN / 4] + 1.0).abs() < 1.0e-4);
        for broken in ["1 / 0", "log(-1)", "9 ^ 99 * x", "tan(w)"] {
            let table = table.with_formula(0..=99, &formula(broken));
            let samples = table.frames().iter().flatten();
            assert!(samples.into_iter().all(|s| s.abs() <= 1.0), "{broken}");
        }
    }

    #[test]
    fn spectral_blends_keep_the_level_where_a_crossfade_has_a_hole() {
        // The same tone, half a cycle apart.
        let table = OwnTable::from_formula("f", 5, &formula("sin(w + y * pi * 0.9)"));
        let middle = |morph| {
            let blended = table.with_blend(0..=4, morph);
            assert!(near(&blended.frames()[0], &table.frames()[0]));
            assert!(near(&blended.frames()[4], &table.frames()[4]));
            let middle = blended.frames()[2].clone();
            middle.iter().fold(0.0_f32, |p, s| p.max(s.abs()))
        };
        assert!(middle(Morph::Crossfade) < 0.2);
        assert!(middle(Morph::Spectral) > 0.98);
    }

    #[test]
    fn filling_up_keeps_what_was_there() {
        let table = OwnTable::from_formula("f", 3, &formula("sin(w * (1 + 2 * y))"));
        for morph in [Morph::Crossfade, Morph::Spectral] {
            let full = table.filled_up(33, morph);
            assert_eq!(full.frames().len(), 33);
            for i in 0..3 {
                assert_eq!(full.frames()[16 * i], table.frames()[i]);
            }
            // Also where the places do not come out even.
            let uneven = table.filled_up(8, morph);
            for (i, place) in [0, 4, 7].into_iter().enumerate() {
                assert_eq!(uneven.frames()[place], table.frames()[i]);
            }
            assert_eq!(table.filled_up(2, morph), table);
            assert_eq!(table.filled_up(99, morph).frames().len(), MAX_FRAMES);
        }
        let one = table.without_range(1..=2);
        let more = one.filled_up(4, Morph::Spectral);
        assert!(more.frames().iter().all(|f| near(f, &one.frames()[0])));
    }

    #[test]
    fn a_loud_frame_in_between_leaves_the_others_alone() {
        // Two squares whose harmonics meet in the middle as high peaks.
        let square = "sign(sin(w + y * pi / 2))";
        let table = OwnTable::from_formula("f", 2, &formula(square));
        let full = table.filled_up(9, Morph::Spectral);
        assert_eq!(full.frames()[0], table.frames()[0]);
        assert_eq!(full.frames()[8], table.frames()[1]);
        let samples = full.frames().iter().flatten();
        assert!(samples.into_iter().all(|s| s.abs() <= 1.0));
    }

    #[test]
    fn frames_move_and_go_together() {
        let table = OwnTable::from_formula("f", 5, &formula("sin(w) * y"));
        let order = |table: &OwnTable| -> Vec<u32> {
            let top = |f: &Vec<f32>| (f[FRAME_LEN / 4] * 4.0).round() as u32;
            table.frames().iter().map(top).collect()
        };
        assert_eq!(order(&table.with_moved(1..=2, true)), [0, 3, 1, 2, 4]);
        assert_eq!(order(&table.with_moved(1..=2, false)), [1, 2, 0, 3, 4]);
        assert_eq!(table.with_moved(0..=2, false), table);
        assert_eq!(table.with_moved(3..=9, true), table);
        assert_eq!(order(&table.without_range(1..=3)), [0, 4]);
        assert_eq!(table.without_range(0..=9).frames().len(), 1);
    }

    #[test]
    fn tools_do_what_they_say() {
        let table = OwnTable::from_formula("f", 2, &formula("0.4 * sin(w + 1 + y) + 0.05"));
        let first = |tool| table.with_tool(0..=1, tool).frames()[0].clone();
        let old = &table.frames()[0];
        let peak = |c: &[f32]| c.iter().fold(0.0_f32, |p, s| p.max(s.abs()));
        assert!((peak(&first(FrameTool::Normalize)) - 1.0).abs() < 1.0e-4);
        assert_eq!(first(FrameTool::Reverse)[0], old[FRAME_LEN - 1]);
        assert_eq!(first(FrameTool::Invert)[7], -old[7]);
        assert_eq!(first(FrameTool::FadeEnds)[0], 0.0);
        let aligned = table.with_tool(0..=1, FrameTool::Align);
        let wanted = OwnTable::from_formula("f", 1, &formula("0.4 * sin(w) + 0.05"));
        for frame in aligned.frames() {
            assert!(near(frame, &wanted.frames()[0]));
        }
    }
}
