//! The three chains of effects: the main one that everything ends in, and FX 1 and FX 2 beside
//! it, for sources that need effects of their own or the same effect twice. A splitter can hand
//! parts of the main sound to them.

use std::sync::Arc;

use crate::effects::parts::{Glide, Splitter, Time};
use crate::effects::{peak, EffectSettings, Rack, SILENCE};
use crate::oscillator::StereoBlock;
use crate::room::Room;
use crate::CONTROL_BLOCK;

/// Names of the chains. The order is part of saved sounds: never reorder.
pub const CHAIN_NAMES: [&str; CHAINS] = ["Main", "FX 1", "FX 2"];
/// Number of chains.
pub const CHAINS: usize = 3;
/// Those beside the main one.
pub const SIDE_CHAINS: usize = CHAINS - 1;

/// Ways to share the main sound between the chains. The order is part of saved sounds: never
/// reorder.
pub const SPLIT_MODES: [&str; 4] = ["Off", "Low / High", "Low / Mid / High", "Mid / Side"];
const TWO_BANDS: usize = 1;
const THREE_BANDS: usize = 2;

/// Seconds in which the sound goes down, and up again, when the splitter changes its mode.
const DIP_SECONDS: f32 = 0.01;

/// Settings of a chain beside the main one.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SideChain {
    /// Its effects.
    pub effects: EffectSettings,
    /// Linear gain at its end.
    pub level: f32,
    /// Goes through the effects of the main chain afterwards, instead of past them.
    pub into_main: bool,
}

impl Default for SideChain {
    fn default() -> Self {
        Self {
            effects: EffectSettings::default(),
            level: 1.0,
            into_main: false,
        }
    }
}

/// Settings of the splitter in front of the main chain.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SplitSettings {
    /// Index into [`SPLIT_MODES`]; the last one for unknown ones. The first part stays in the
    /// main chain, the others go to FX 1 and FX 2.
    pub mode: usize,
    /// Where the bands meet, in Hertz.
    pub hertz: [f32; 2],
}

impl Default for SplitSettings {
    fn default() -> Self {
        Self {
            mode: 0,
            hertz: [200.0, 2_500.0],
        }
    }
}

/// Shares the main sound out.
#[derive(Debug, Clone, Default)]
struct Split {
    mode: usize,
    bands: Splitter,
    /// Loudness, for the moment in which the mode changes.
    dip: Glide,
    /// Its filters still put out sound.
    rings: bool,
}

impl Split {
    fn run(&mut self, s: &SplitSettings, chains: &mut [StereoBlock; CHAINS], time: &Time) {
        let wanted = s.mode.min(SPLIT_MODES.len() - 1);
        let mut filter_time = *time;
        if time.coefficient >= 1.0 {
            self.dip = Glide::at(1.0);
        }
        let step = time.len as f32 / (DIP_SECONDS * time.sample_rate);
        if self.mode == wanted {
            self.dip.aim((self.dip.now() + step).min(1.0), time);
        } else if time.coefficient >= 1.0 || self.dip.now() <= 0.0 {
            self.mode = wanted;
            self.bands = Splitter::default();
            filter_time.coefficient = 1.0;
            self.dip.aim(self.dip.now(), time);
        } else {
            self.dip.aim((self.dip.now() - step).max(0.0), time);
        }
        if self.mode == 0 && self.dip.is_steady_at(1.0) {
            self.rings = false;
            return;
        }
        let [low, high] = s.hertz;
        self.bands.follow([low, high.max(low)], &filter_time);
        let mut loudest = 0.0_f32;
        let [[ml, mr], [al, ar], [bl, br]] = chains;
        let mains = ml.iter_mut().zip(mr);
        let sides = al.iter_mut().zip(ar).zip(bl.iter_mut().zip(br));
        for ((ml, mr), ((al, ar), (bl, br))) in mains.zip(sides).take(time.len) {
            let x = [*ml, *mr];
            let mut parts = match self.mode {
                0 => [x, [0.0; 2], [0.0; 2]],
                TWO_BANDS => {
                    let [low, high] = self.bands.two(x);
                    [low, high, [0.0; 2]]
                }
                THREE_BANDS => self.bands.three(x),
                _ => {
                    let (middle, side) = (0.5 * (x[0] + x[1]), 0.5 * (x[0] - x[1]));
                    [[middle; 2], [side, -side], [0.0; 2]]
                }
            };
            // Behind the filters: they still sound when their input is already silent.
            let dip = self.dip.next();
            for x in parts.iter_mut().flatten() {
                loudest = loudest.max(x.abs());
                *x *= dip;
            }
            let [main, a, b] = parts;
            [*ml, *mr] = main;
            (*al, *ar) = (*al + a[0], *ar + a[1]);
            (*bl, *br) = (*bl + b[0], *br + b[1]);
        }
        self.rings = loudest > SILENCE;
    }
}

/// How a chain beside the main one ends.
#[derive(Debug, Clone, Copy, Default)]
struct End {
    level: Glide,
    /// Share that goes into the main chain.
    into_main: Glide,
}

/// All chains with their effects. Everything but the creation is real-time safe.
#[derive(Debug, Clone)]
pub struct Buses {
    racks: [Rack; CHAINS],
    ends: [End; SIDE_CHAINS],
    split: Split,
    /// Something sounded in the last block.
    heard: bool,
}

/// Length and surroundings of a block.
#[derive(Debug, Clone, Copy)]
pub struct Surroundings {
    pub len: usize,
    pub sample_rate: f32,
    /// Quarter notes per minute.
    pub tempo: f32,
    /// How far to move towards the settings (1 = jump).
    pub coefficient: f32,
}

impl Buses {
    /// Allocates the memory for all echoes.
    pub fn new(sample_rate: f32) -> Self {
        Self {
            racks: std::array::from_fn(|_| Rack::new(sample_rate)),
            ends: Default::default(),
            split: Split::default(),
            heard: false,
        }
    }

    /// Chooses the room of all convolvers. The caller keeps it as long as this may hold it.
    pub fn set_room(&mut self, room: &Option<Arc<Room>>) {
        self.racks.iter_mut().for_each(|r| r.set_room(room));
    }

    /// Whether something still sounds after the notes have ended.
    pub fn rings(&self) -> bool {
        self.split.rings || self.racks.iter().any(Rack::rings)
    }

    /// Silences all echoes at once.
    pub fn clear(&mut self) {
        self.racks.iter_mut().for_each(Rack::clear);
        self.split = Split::default();
        self.heard = false;
    }

    /// Call instead of `process` while nothing sounds: the settings then apply at once.
    pub fn rest(&mut self) {
        self.heard = false;
    }

    /// Sends what goes into every chain through the effects and returns the sum.
    pub fn process(
        &mut self,
        main: &EffectSettings,
        sides: &[SideChain; SIDE_CHAINS],
        split: &SplitSettings,
        mut chains: [StereoBlock; CHAINS],
        s: &Surroundings,
    ) -> StereoBlock {
        let len = s.len.min(CONTROL_BLOCK);
        if len == 0 {
            return chains[0];
        }
        let time = Time {
            len,
            sample_rate: s.sample_rate,
            tempo: s.tempo,
            coefficient: if self.heard { s.coefficient } else { 1.0 },
        };
        let mut loudest = chains.iter().map(|c| peak(c, len)).fold(0.0, f32::max);
        self.split.run(split, &mut chains, &time);
        let [mut out, sounds @ ..] = chains;
        let mut past = [[0.0; CONTROL_BLOCK]; 2];
        let [main_rack, racks @ ..] = &mut self.racks;
        let sides = sides.iter().zip(sounds).zip(racks).zip(&mut self.ends);
        for (((side, mut sound), rack), end) in sides {
            end.level.follow(side.level, &time);
            let into_main = if side.into_main { 1.0 } else { 0.0 };
            end.into_main.follow(into_main, &time);
            if peak(&sound, len) <= SILENCE && !rack.rings() {
                // Costs nothing until something comes.
                end.level = Glide::at(side.level);
                end.into_main = Glide::at(into_main);
                continue;
            }
            let effects = &side.effects;
            rack.process(
                effects,
                &mut sound,
                len,
                s.sample_rate,
                s.tempo,
                s.coefficient,
            );
            let [left, right] = &sound;
            for (i, (l, r)) in left.iter().zip(right).enumerate().take(len) {
                let (level, share) = (end.level.next(), end.into_main.next());
                for (side, x) in [l, r].into_iter().enumerate() {
                    out[side][i] += share * level * x;
                    past[side][i] += (1.0 - share) * level * x;
                }
            }
        }
        main_rack.process(main, &mut out, len, s.sample_rate, s.tempo, s.coefficient);
        for (out, past) in out.iter_mut().zip(&past) {
            for (x, past) in out.iter_mut().zip(past) {
                *x += past;
            }
        }
        loudest = loudest.max(peak(&out, len));
        self.heard = loudest > SILENCE || self.rings();
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::smoothing::block_coefficient;

    const RATE: f32 = 48_000.0;

    struct Sound {
        main: EffectSettings,
        sides: [SideChain; SIDE_CHAINS],
        split: SplitSettings,
    }

    impl Default for Sound {
        fn default() -> Self {
            Self {
                main: EffectSettings::default(),
                sides: [SideChain::default(); SIDE_CHAINS],
                split: SplitSettings::default(),
            }
        }
    }

    /// Sends tones into the main chain; `sound` changes the settings before every block.
    fn run(blocks: usize, mut sound: impl FnMut(usize) -> Sound) -> [Vec<f32>; 2] {
        let mut buses = Buses::new(RATE);
        let mut out = [vec![], vec![]];
        for b in 0..blocks {
            let mut chains = [[[0.0; CONTROL_BLOCK]; 2]; CHAINS];
            for (side, hz) in chains[0].iter_mut().zip([60.0, 6_000.0]) {
                for (i, x) in side.iter_mut().enumerate() {
                    *x = tone(hz, b * CONTROL_BLOCK + i);
                }
            }
            let s = sound(b);
            let around = Surroundings {
                len: CONTROL_BLOCK,
                sample_rate: RATE,
                tempo: 120.0,
                coefficient: block_coefficient(CONTROL_BLOCK, RATE),
            };
            let block = buses.process(&s.main, &s.sides, &s.split, chains, &around);
            for (out, side) in out.iter_mut().zip(&block) {
                out.extend(side);
            }
        }
        out
    }

    fn tone(hz: f32, i: usize) -> f32 {
        0.3 * (std::f32::consts::TAU * (hz * i as f32 / RATE).fract()).sin()
    }

    fn peak_of(samples: &[f32]) -> f32 {
        samples.iter().fold(0.0, |p, x| p.max(x.abs()))
    }

    /// Peaks between samples would not show in the largest sample.
    fn power(samples: &[f32]) -> f32 {
        samples.iter().map(|x| x * x).sum::<f32>()
    }

    #[test]
    fn a_split_sound_comes_together_again() {
        let dry = run(300, |_| Sound::default());
        assert_eq!(
            dry[0][5],
            tone(60.0, 5),
            "without a splitter nothing changes"
        );
        for mode in 1..SPLIT_MODES.len() {
            let split = run(300, |_| {
                let mut s = Sound::default();
                s.split.mode = mode;
                s
            });
            for side in 0..2 {
                let level = power(&split[side][4_800..]) / power(&dry[side][4_800..]);
                assert!((level - 1.0).abs() < 0.02, "{mode}, {side}: {level}");
            }
        }
    }

    #[test]
    fn every_part_of_a_split_sound_goes_its_own_way() {
        // With both other chains silent only the first part is left.
        let first = |mode: usize| {
            let out = run(300, |_| {
                let mut s = Sound::default();
                s.split.mode = mode;
                s.sides.iter_mut().for_each(|c| c.level = 0.0);
                s
            });
            out.map(|side| peak_of(&side[4_800..]))
        };
        let [low, high] = first(TWO_BANDS);
        assert!(low > 0.29 && high < 0.001, "{low} {high}");
        let [low, high] = first(THREE_BANDS);
        assert!(low > 0.29 && high < 0.001, "{low} {high}");
        let [left, right] = first(3);
        assert!((left - right).abs() < 1.0e-6 && left > 0.29);
    }

    #[test]
    fn changing_the_splitter_and_the_ways_does_not_click() {
        let out = run(1_500, |b| {
            let mut s = Sound::default();
            s.split.mode = b / 150 % SPLIT_MODES.len();
            s.split.hertz = [[200.0, 2_500.0], [2_000.0, 300.0]][b / 350 % 2];
            s.sides[0].into_main = b / 200 % 2 == 0;
            s.sides[1].level = if b / 90 % 2 == 0 { 1.0 } else { 0.2 };
            s
        });
        let steps = out[0].windows(2).map(|w| (w[1] - w[0]).abs());
        // The low tone moves by 0.0024 per sample, a little more while the bands move; a cut
        // would be a step of up to 0.3.
        let steepest = steps.fold(0.0, f32::max);
        assert!(steepest < 0.01, "{steepest}");
    }

    /// A low tone that ends after some blocks, and how the splitter follows it.
    fn low_tone(split: impl Fn(usize) -> SplitSettings, blocks: usize, end: usize) -> Vec<f32> {
        let mut buses = Buses::new(RATE);
        let mut out = vec![];
        for b in 0..blocks {
            let mut chains = [[[0.0; CONTROL_BLOCK]; 2]; CHAINS];
            for side in chains[0].iter_mut().filter(|_| b < end) {
                for (i, x) in side.iter_mut().enumerate() {
                    *x = tone(65.0, b * CONTROL_BLOCK + i);
                }
            }
            let around = Surroundings {
                len: CONTROL_BLOCK,
                sample_rate: RATE,
                tempo: 120.0,
                coefficient: block_coefficient(CONTROL_BLOCK, RATE),
            };
            let sides = [SideChain::default(); SIDE_CHAINS];
            if b >= end && !buses.rings() {
                buses.rest();
                break;
            }
            let main = EffectSettings::default();
            out.extend(buses.process(&main, &sides, &split(b), chains, &around)[0]);
        }
        out
    }

    #[test]
    fn the_mode_can_change_at_any_moment_of_a_wave() {
        for hertz in [20.0, 40.0, 200.0] {
            for at in 100..124 {
                for (from, to) in [(0, 1), (1, 0), (2, 3), (1, 2)] {
                    let split = |b: usize| SplitSettings {
                        mode: if b < at { from } else { to },
                        hertz: [hertz, 2_500.0],
                    };
                    let out = low_tone(split, 250, 250);
                    let steps = out.windows(2).map(|w| (w[1] - w[0]).abs());
                    let steepest = steps.fold(0.0, f32::max);
                    // The tone alone reaches 0.0026.
                    assert!(
                        steepest < 0.005,
                        "{hertz}, {at}, {from} to {to}: {steepest}"
                    );
                }
            }
        }
    }

    #[test]
    fn the_filters_of_the_splitter_die_away() {
        for mode in [1, 2] {
            let split = |_: usize| SplitSettings {
                mode,
                ..Default::default()
            };
            let out = low_tone(split, 5_000, 107);
            assert!(out.len() > 108 * CONTROL_BLOCK, "stops at once");
            assert!(out.len() < 1_000 * CONTROL_BLOCK, "never stops");
            assert!(out[out.len() - 1].abs() < 2.0 * SILENCE);
        }
    }

    #[test]
    fn after_a_rest_and_after_a_reset_settings_apply_at_once() {
        let around = Surroundings {
            len: CONTROL_BLOCK,
            sample_rate: RATE,
            tempo: 120.0,
            coefficient: block_coefficient(CONTROL_BLOCK, RATE),
        };
        let loud = [[[0.3; CONTROL_BLOCK]; 2]; CHAINS];
        let main = EffectSettings::default();
        let sides = [SideChain::default(); SIDE_CHAINS];
        let quiet = sides.map(|s| SideChain { level: 0.1, ..s });
        let split = |mode: usize| SplitSettings {
            mode,
            ..Default::default()
        };
        let fresh = Buses::new(RATE).process(&main, &quiet, &split(3), loud, &around);
        for reset in [false, true] {
            let mut buses = Buses::new(RATE);
            for _ in 0..20 {
                buses.process(&main, &sides, &split(0), loud, &around);
            }
            if reset {
                buses.process(&main, &sides, &split(1), loud, &around);
                buses.clear();
            } else {
                buses.rest();
            }
            assert_eq!(
                buses.process(&main, &quiet, &split(3), loud, &around),
                fresh
            );
        }
    }

    #[test]
    fn a_side_chain_can_end_in_the_main_one() {
        let level = |into_main: bool| {
            let out = run(300, |_| {
                let mut s = Sound::default();
                s.split.mode = 3;
                s.sides[0].into_main = into_main;
                s.main.enabled[10] = true;
                s.main.utility.gain = 0.0;
                s
            });
            peak_of(&out[0][4_800..])
        };
        assert!(level(true) < 1.0e-6 && level(false) > 0.1);
    }
}
