//! New sounds by chance. They are written as text like the factory presets, from choices that
//! go together, so that most of them are of use.

use std::fmt::Write;
use std::sync::Arc;

use soundify_dsp::{filter_morphs, FACTORY_NAMES, FILTER_TYPES, LFO_SHAPES, WARP_MODES};

use crate::factory_presets::sound_from_text;
use crate::instrument::Instrument;
use crate::params::ParamId;
use crate::preset::Preset;
use crate::shared::SharedState;
use crate::store::{ParamAccess, ParamStore};
use crate::value::Curve;

/// Numbers of the sounds that [`random_sound`] can make.
pub const RANDOM_SOUNDS: u32 = 1_000_000;

struct Dice(u64);

impl Dice {
    fn next(&mut self) -> f32 {
        // SplitMix64
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut x = self.0;
        x = (x ^ x >> 30).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        x = (x ^ x >> 27).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((x ^ x >> 31) >> 40) as f32 / (1u64 << 24) as f32
    }

    fn within(&mut self, low: f32, high: f32) -> f32 {
        low + (high - low) * self.next()
    }

    /// Like `within`, but evenly by ear.
    fn hertz(&mut self, low: f32, high: f32) -> f32 {
        low * (high / low).powf(self.next())
    }

    fn chance(&mut self, percent: f32) -> bool {
        self.next() * 100.0 < percent
    }

    fn pick<T: Copy>(&mut self, all: &[T]) -> T {
        all[((self.next() * all.len() as f32) as usize).min(all.len() - 1)]
    }
}

/// What a kind of sound has in common.
struct Kind {
    octave: i32,
    /// Lowest and highest in milliseconds.
    attack: (f32, f32),
    decay: (f32, f32),
    release: (f32, f32),
    /// Loudness of a held note in decibels; none dies away.
    sustain: Option<f32>,
    cutoff: (f32, f32),
    voices: &'static [u32],
    reverb: (f32, f32),
    mono: bool,
    sub: f32,
}

const KINDS: [Kind; 5] = [
    // Bass
    Kind {
        octave: -1,
        attack: (0.0, 5.0),
        decay: (300.0, 1_500.0),
        release: (80.0, 250.0),
        sustain: Some(-3.0),
        cutoff: (150.0, 1_200.0),
        voices: &[1, 1, 2, 3],
        reverb: (0.0, 8.0),
        mono: true,
        sub: 60.0,
    },
    // Lead
    Kind {
        octave: 0,
        attack: (0.0, 20.0),
        decay: (400.0, 1_500.0),
        release: (100.0, 400.0),
        sustain: Some(-2.0),
        cutoff: (900.0, 6_000.0),
        voices: &[1, 3, 5, 7],
        reverb: (8.0, 25.0),
        mono: true,
        sub: 10.0,
    },
    // Pad
    Kind {
        octave: 0,
        attack: (200.0, 1_200.0),
        decay: (1_000.0, 3_000.0),
        release: (700.0, 2_500.0),
        sustain: Some(-2.0),
        cutoff: (500.0, 4_000.0),
        voices: &[3, 5, 7],
        reverb: (25.0, 50.0),
        mono: false,
        sub: 20.0,
    },
    // Pluck
    Kind {
        octave: 0,
        attack: (0.0, 3.0),
        decay: (250.0, 1_000.0),
        release: (150.0, 700.0),
        sustain: None,
        cutoff: (400.0, 2_500.0),
        voices: &[1, 1, 3, 5],
        reverb: (10.0, 35.0),
        mono: false,
        sub: 10.0,
    },
    // Keys
    Kind {
        octave: 0,
        attack: (0.0, 10.0),
        decay: (1_000.0, 4_000.0),
        release: (200.0, 600.0),
        sustain: Some(-14.0),
        cutoff: (800.0, 5_000.0),
        voices: &[1, 2, 3],
        reverb: (10.0, 30.0),
        mono: false,
        sub: 15.0,
    },
];

/// Filters that leave enough of every sound, and how often they come.
const FILTERS: [(&str, u32); 14] = [
    ("Low 12", 4),
    ("Low 24", 6),
    ("Ladder 12", 2),
    ("Ladder 24", 4),
    ("Dirty 12", 2),
    ("Dirty 24", 3),
    ("Low + Peak", 2),
    ("Morph Notch 12", 1),
    ("Morph Notch 24", 1),
    ("Two Peaks", 1),
    ("Two Notches", 1),
    ("Phaser", 1),
    ("Vowel", 1),
    ("Formant", 1),
];

/// A sound by chance; the same number always gives the same one. It is played once without
/// being heard, to make it as loud as the others; that takes about a tenth of a second.
pub fn random_sound(number: u32) -> Preset {
    let number = number % RANDOM_SOUNDS;
    let name = format!("Random {number}");
    let text = write_sound(number);
    let make = |text: &str| sound_from_text(&name, text).0;
    let sound = make(&text);
    let (peak, loud) = loudness(&sound);
    if loud < -90.0 {
        return sound;
    }
    let change = (LOUDNESS - loud).min(HIGHEST_PEAK - peak).min(MOST_GAIN);
    let knob = if change < 0.0 {
        "master"
    } else {
        "fx_utility_gain"
    };
    make(&format!("{text}{knob} {change:.1} dB"))
}

/// In decibels: how loud a chord is, the highest peak and the most that is added.
const LOUDNESS: f32 = -16.0;
const HIGHEST_PEAK: f32 = -2.0;
const MOST_GAIN: f32 = 20.0;

/// Peak and loudness of the loudest fifth of a second of a chord, in decibels.
fn loudness(sound: &Preset) -> (f32, f32) {
    const RATE: usize = 48_000;
    const BLOCK: usize = RATE / 100;
    let (params, shared) = (ParamStore::default(), Arc::new(SharedState::default()));
    // It was written a moment ago and can be read.
    let _ = sound.apply(&params, &shared);
    let mut instrument = Instrument::new(RATE as f32, shared);
    let get = |id| params.get(id);
    instrument.begin_block(get, None, true);
    for note in [48, 55, 64] {
        instrument.note_on(note, 0.8);
    }
    let (mut peak, mut loud) = (0.0_f32, 0.0_f32);
    for _ in 0..7 {
        let mut squares = 0.0;
        for _ in 0..20 {
            let (mut l, mut r) = ([0.0; BLOCK], [0.0; BLOCK]);
            instrument.begin_block(get, None, true);
            instrument.process(&mut l, &mut r);
            for s in l.iter().chain(&r) {
                peak = peak.max(s.abs());
                squares += s * s;
            }
        }
        loud = loud.max((squares / (40 * BLOCK) as f32).sqrt());
    }
    let db = |x: f32| 20.0 * x.max(1.0e-6).log10();
    (db(peak), db(loud))
}

fn write_sound(number: u32) -> String {
    let mut dice = Dice(u64::from(number));
    let kind = &KINDS[(dice.next() * KINDS.len() as f32) as usize % KINDS.len()];
    let mut text = String::new();
    // Writing to a text cannot fail.
    macro_rules! set {
        ($($part:tt)*) => {{ let _ = writeln!(text, $($part)*); }};
    }
    let mut moved = vec!["a_position"];

    for (osc, percent) in [("a", 100.0), ("b", 60.0), ("c", 20.0)] {
        if !dice.chance(percent) {
            continue;
        }
        set!("{osc}_table {}", dice.pick(&FACTORY_NAMES));
        set!("{osc}_position {:.0} %", dice.within(0.0, 100.0));
        set!("{osc}_octave {}", kind.octave);
        let voices = dice.pick(kind.voices);
        set!("{osc}_unison {voices}");
        set!("{osc}_detune {:.0} ct", dice.within(6.0, 24.0));
        if osc == "a" {
            if dice.chance(45.0) {
                set!("a_warp {}", dice.pick(&WARP_MODES[1..]));
                set!("a_warp_amount {:.0} %", dice.within(10.0, 55.0));
                moved.push("a_warp_amount");
            }
        } else {
            set!("{osc}_level {:.1} dB", dice.within(-12.0, -4.0));
            set!("{osc}_semitones {}", dice.pick(&[0, 0, 0, 7, 12, 12, -12]));
            set!("{osc}_fine {:.0} ct", dice.within(-8.0, 8.0));
        }
    }
    if dice.chance(kind.sub) {
        set!("sub_level {:.1} dB", dice.within(-12.0, -4.0));
    }
    if dice.chance(20.0) {
        set!("noise_level {:.0} dB", dice.within(-36.0, -22.0));
    }

    if dice.chance(85.0) {
        let all: Vec<&str> = (FILTERS.iter())
            .flat_map(|(name, often)| std::iter::repeat_n(*name, *often as usize))
            .collect();
        let filter = dice.pick(&all);
        set!("f_type {filter}");
        set!(
            "f_cutoff {:.0} Hz",
            dice.hertz(kind.cutoff.0, kind.cutoff.1)
        );
        set!("f_resonance {:.0} %", dice.within(0.0, 55.0));
        set!("f_key_tracking {:.0} %", dice.within(0.0, 100.0));
        if dice.chance(35.0) {
            set!("f_drive {:.0} %", dice.within(10.0, 60.0));
        }
        let place = FILTER_TYPES.iter().position(|t| *t == filter);
        if place.is_some_and(filter_morphs) {
            // Not as far as only the highs are left.
            set!("f_morph {:.0} %", dice.within(0.0, 60.0));
            moved.push("f_morph");
        }
        if dice.chance(75.0) {
            set!("e_attack {:.0} ms", dice.within(0.0, kind.attack.1));
            set!(
                "e_decay {:.0} ms",
                dice.within(kind.decay.0, kind.decay.1) * 0.6
            );
            set!("env_2 > f_cutoff {:.0} %", dice.within(8.0, 40.0));
        }
        moved.push("f_cutoff");
    }

    set!(
        "amp_attack {:.0} ms",
        dice.within(kind.attack.0, kind.attack.1)
    );
    set!(
        "amp_decay {:.0} ms",
        dice.within(kind.decay.0, kind.decay.1)
    );
    set!(
        "amp_release {:.0} ms",
        dice.within(kind.release.0, kind.release.1)
    );
    match kind.sustain {
        Some(level) => set!("amp_sustain {level} dB"),
        None => set!("amp_sustain 0 %"),
    }
    if kind.mono && dice.chance(60.0) {
        set!("voice_mono On; voice_legato On");
        set!("voice_glide {:.0} ms", dice.within(20.0, 120.0));
    }

    for (lfo, percent) in [("lfo_1", 65.0), ("lfo_2", 35.0)] {
        if !dice.chance(percent) {
            continue;
        }
        let rate = dice.pick(&["2 bars", "1 bar", "1/2", "1/4", "1/8", "1/8 T", "1/16"]);
        set!("{lfo}_sync_rate {rate}");
        set!("{lfo}_shape {}", dice.pick(&LFO_SHAPES));
        set!("{lfo}_smooth {:.0} %", dice.within(5.0, 25.0));
        let target = dice.pick(&moved);
        set!("{lfo} > {target} {:.0} %", dice.within(6.0, 30.0));
    }
    if dice.chance(30.0) {
        let target = dice.pick(&moved);
        set!("random > {target} {:.0} %", dice.within(4.0, 15.0));
    }

    if dice.chance(30.0) {
        set!("dist_drive {:.0} %", dice.within(8.0, 35.0));
        set!("dist_mix {:.0} %", dice.within(30.0, 100.0));
    }
    if dice.chance(45.0) {
        let effect = dice.pick(&["cho", "pha", "fla", "hyp"]);
        set!("{effect}_mix {:.0} %", dice.within(15.0, 45.0));
    }
    if dice.chance(40.0) {
        set!("del_sync_left {}", dice.pick(&["1/8", "1/8 D", "1/4"]));
        set!("del_sync_right {}", dice.pick(&["1/8", "1/8 D", "1/4"]));
        set!("del_mix {:.0} %", dice.within(8.0, 28.0));
    }
    let reverb = dice.within(kind.reverb.0, kind.reverb.1);
    if reverb > 4.0 {
        set!("rev_mix {reverb:.0} %");
    }
    text
}

/// Moves some knobs of the current sound a little. Pitch and loudness stay.
pub fn vary(params: &dyn ParamAccess, seed: u32) {
    /// How many of them, in percent, and how far at most.
    const SHARE: f32 = 35.0;
    const FAR: f32 = 0.12;
    let mut dice = Dice(u64::from(seed));
    for id in ParamId::all() {
        let (chosen, way) = (dice.chance(SHARE), dice.within(-FAR, FAR));
        if chosen && may_vary(id) {
            let position = (params.get(id) + way).clamp(0.0, 1.0);
            params.change(id, position);
        }
    }
}

fn may_vary(id: ParamId) -> bool {
    /// Parts of the keys of what sets pitch or loudness.
    const KEPT: [&str; 9] = [
        "level",
        "gain",
        "master",
        "fine",
        "pitch",
        "semitones",
        "octave",
        "sustain",
        "_db",
    ];
    let spec = id.spec();
    let steps = matches!(spec.curve, Curve::Steps { .. });
    id.part().is_some() && !steps && !KEPT.iter().any(|k| spec.key.contains(k))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_random_sound_is_written_correctly() {
        for number in 0..3_000 {
            let (_, wrong) = sound_from_text("x", &write_sound(number));
            assert!(wrong.is_empty(), "{number}: {wrong:?}");
        }
        assert_eq!(random_sound(5), random_sound(5));
        assert_ne!(write_sound(5), write_sound(6));
    }

    #[test]
    fn random_sounds_are_equally_loud() {
        for number in 0..40 {
            let (peak, loud) = loudness(&random_sound(number));
            assert!((-28.0..-14.0).contains(&loud), "{number}: {loud}");
            assert!(peak < 0.0, "{number}: {peak}");
        }
    }

    #[test]
    fn variations_stay_near_and_keep_pitch_and_level() {
        let params = ParamStore::default();
        vary(&params, 3);
        let mut changed = 0;
        for id in ParamId::all() {
            let way = (params.get(id) - id.spec().default).abs();
            assert!(way < 0.13, "{}", id.spec().key);
            changed += u32::from(way > 0.0);
        }
        assert!(changed > 20);
        for id in [ParamId::MASTER, ParamId::SUB_LEVEL, ParamId::FILTER_ENABLED] {
            assert_eq!(params.get(id), id.spec().default);
        }
    }
}
