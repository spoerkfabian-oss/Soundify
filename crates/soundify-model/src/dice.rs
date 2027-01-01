//! New sounds by chance. They are written as text like the factory presets, from choices that
//! go together, so that most of them are of use.

use std::fmt::Write;
use std::sync::Arc;

use soundify_dsp::{
    filter_morphs, FACTORY_NAMES, FILTER_TYPES, LFO_SHAPES, OSCILLATOR_COUNT, WARP_MODES,
};

use crate::factory_presets::sound_from_text;
use crate::instrument::Instrument;
use crate::instrument_store::InstrumentStatus;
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
    let (params, shared) = (ParamStore::default(), Arc::new(SharedState::default()));
    // It was written a moment ago and can be read.
    let _ = sound.apply(&params, &shared);
    let (peak, loud) = loudness(&params, shared);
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
fn loudness(params: &dyn ParamAccess, shared: Arc<SharedState>) -> (f32, f32) {
    const RATE: usize = 48_000;
    const BLOCK: usize = RATE / 100;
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

/// Changes the current sound. `wildness` from 0 to 1 says how far: first knobs move a little,
/// then more and further, and from a third on whole parts come from a random sound. What is
/// assigned to what, patterns and macros stay, and the loudness does as far as possible. Takes
/// some tenths of a second, because it listens to the result.
pub fn vary(params: &dyn ParamAccess, shared: &SharedState, seed: u32, wildness: f32) {
    /// Later tries are tamer: they are more like the sound that is known to be good.
    const TRIES: [f32; 5] = [1.0, 0.9, 0.7, 0.5, 0.25];
    let old: Vec<f32> = ParamId::all().map(|id| params.get(id)).collect();
    let loading = (0..OSCILLATOR_COUNT)
        .any(|o| matches!(shared.instruments().status(o), InstrumentStatus::Loading));
    // It cannot be heard yet, so nobody would notice if it got much louder.
    let wildness = wildness.clamp(0.0, if loading { TAME } else { 1.0 });
    let shared = Arc::new(shared.copy_sound());
    let before = listen(params, &shared);
    let routes = shared.matrix().assignments();
    let master_moves = routes
        .iter()
        .any(|a| a.enabled && a.target == ParamId::MASTER);

    let mut best: Option<(f32, ParamStore)> = None;
    for (i, part) in TRIES.into_iter().enumerate() {
        let seed = u64::from(seed) + ((i as u64) << 32);
        let draft = changed(&old, seed, wildness * part);
        let (peak, loud) = listen(&draft, &shared);
        let highest = before.0.max(HIGHEST_PEAK);
        let wanted = if before.1 > SILENT {
            before.1 - loud
        } else {
            0.0
        };
        let turned = turn_master(&draft, wanted.min(highest - peak));
        let after = if master_moves {
            // Then the knob is only a part of it.
            listen(&draft, &shared).1
        } else {
            loud + turned
        };
        let change = if before.1 > SILENT {
            after - before.1
        } else {
            0.0
        };
        // Too loud is worse than too soft.
        let wrong = if change > 0.0 { 3.0 * change } else { -change };
        if best.as_ref().is_none_or(|(least, _)| wrong < *least) {
            best = Some((wrong, draft));
        }
        if wrong < CLOSE {
            break;
        }
    }
    let Some((_, new)) = best.filter(|(wrong, _)| *wrong < MOST_WRONG) else {
        return;
    };
    for (id, old) in ParamId::all().zip(&old) {
        if new.get(id) != *old {
            params.change(id, new.get(id));
        }
    }
}

/// Softer than this there is nothing to compare, in decibels.
const SILENT: f32 = -70.0;
/// So near to the loudness before is good enough, in decibels. More would add up when the
/// user rolls again and again.
const CLOSE: f32 = 0.5;
/// A change that is further away has broken the sound.
const MOST_WRONG: f32 = 20.0;

/// Peak and loudness once the sound has started: a slow attack would seem soft.
fn listen(params: &dyn ParamAccess, shared: &Arc<SharedState>) -> (f32, f32) {
    const LONGEST_ATTACK: f32 = 0.3;
    let heard = ParamStore::default();
    for id in ParamId::all() {
        heard.change(id, params.get(id));
    }
    let attack = ParamId::AMP_ATTACK.spec().curve;
    let longest = attack.position(LONGEST_ATTACK);
    heard.change(
        ParamId::AMP_ATTACK,
        params.get(ParamId::AMP_ATTACK).min(longest),
    );
    let [delay, ..] = ParamId::envelope_extras(0);
    heard.change(delay, 0.0);
    loudness(&heard, shared.clone())
}

/// Returns how far it could be turned, in decibels.
fn turn_master(params: &ParamStore, decibels: f32) -> f32 {
    let curve = ParamId::MASTER.spec().curve;
    let gain = || curve.value(params.get(ParamId::MASTER)).max(1.0e-6);
    let before = gain();
    let wanted = before * 10.0_f32.powf(decibels / 20.0);
    params.change(ParamId::MASTER, curve.position(wanted));
    20.0 * (gain() / before).log10()
}

/// Up to this wildness no part is exchanged.
const TAME: f32 = 0.3;

/// Groups of parameters that only make sense together.
const TOGETHER: [&[&str]; 15] = [
    &["Oscillator A"],
    &["Oscillator B"],
    &["Oscillator C"],
    &["Sub", "Noise"],
    &["Filter"],
    &["Amp Envelope"],
    &["Env 2"],
    &["LFO 1"],
    &["LFO 2"],
    &["Hyper"],
    &["Distortion"],
    &["Flanger", "Phaser"],
    &["Chorus"],
    &["Delay"],
    &["Reverb"],
];

fn changed(old: &[f32], seed: u64, wildness: f32) -> ParamStore {
    let draft = ParamStore::default();
    for (id, position) in ParamId::all().zip(old) {
        draft.change(id, *position);
    }
    let mut dice = Dice(seed);
    let exchanged = (wildness - TAME).max(0.0) / (1.0 - TAME) * 90.0;
    let new: Vec<&str> = TOGETHER
        .iter()
        .filter(|_| dice.chance(exchanged))
        .flat_map(|groups| groups.iter().copied())
        .collect();
    let other = ParamStore::default();
    if !new.is_empty() {
        let number = (dice.next() * RANDOM_SOUNDS as f32) as u32;
        let (sound, _) = sound_from_text("", &write_sound(number));
        // It was written a moment ago and can be read.
        let _ = sound.apply(&other, &SharedState::default());
    }
    let (share, far) = (15.0 + 55.0 * wildness, 0.03 + 0.3 * wildness);
    for id in ParamId::all() {
        let (chosen, way) = (dice.chance(share), dice.within(-far, far));
        if new.contains(&id.spec().group) {
            draft.change(id, other.get(id));
        } else if chosen && may_vary(id) {
            draft.change(id, (draft.get(id) + way).clamp(0.0, 1.0));
        }
    }
    draft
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

    fn playing(number: u32) -> (ParamStore, SharedState) {
        let (params, shared) = (ParamStore::default(), SharedState::default());
        let _ = random_sound(number).apply(&params, &shared);
        (params, shared)
    }

    fn heard(params: &ParamStore, shared: &SharedState) -> (f32, f32) {
        loudness(params, Arc::new(shared.copy_sound()))
    }

    #[test]
    fn random_sounds_are_equally_loud() {
        for number in 0..40 {
            let (params, shared) = playing(number);
            let (peak, loud) = heard(&params, &shared);
            assert!((-28.0..-14.0).contains(&loud), "{number}: {loud}");
            assert!(peak < 0.0, "{number}: {peak}");
        }
    }

    #[test]
    fn the_wilder_the_further_away() {
        let distance = |wildness: f32| -> f32 {
            let old = vec![0.5; ParamId::COUNT];
            let ways = (0..20).flat_map(|seed| {
                let new = changed(&old, seed, wildness);
                ParamId::all().map(move |id| (new.get(id) - 0.5).abs())
            });
            ways.sum()
        };
        let steps = [0.0, 0.2, 0.4, 0.6, 0.8, 1.0].map(distance);
        assert!(steps.is_sorted_by(|a, b| a * 1.2 < *b), "{steps:?}");
    }

    fn heard_once_started(params: &ParamStore, shared: &SharedState) -> (f32, f32) {
        listen(params, &Arc::new(shared.copy_sound()))
    }

    #[test]
    fn changed_sounds_can_be_heard_and_are_not_louder() {
        for number in 0..16 {
            let (params, shared) = playing(number);
            let (peak_before, before) = heard_once_started(&params, &shared);
            vary(&params, &shared, number, (number % 4) as f32 / 3.0);
            let (peak, after) = heard_once_started(&params, &shared);
            assert!(after > before - 6.0, "{number}: {before} to {after}");
            assert!(after < before + 1.0, "{number}: {before} to {after}");
            let highest = peak_before.max(HIGHEST_PEAK) + 0.5;
            assert!(peak < highest, "{number}: {peak_before} to {peak}");
        }
    }

    #[test]
    fn many_rolls_do_not_fade_away() {
        let (params, shared) = (ParamStore::default(), SharedState::default());
        let (_, before) = heard_once_started(&params, &shared);
        for seed in 0..20 {
            vary(&params, &shared, seed, 0.5);
        }
        let (_, after) = heard_once_started(&params, &shared);
        assert!((after - before).abs() < 4.0, "{before} to {after}");
    }

    #[test]
    fn a_slow_attack_is_not_taken_for_a_soft_sound() {
        let (params, shared) = (ParamStore::default(), SharedState::default());
        let (_, normal) = heard_once_started(&params, &shared);
        params.change(ParamId::AMP_ATTACK, 1.0);
        let (_, slow) = heard_once_started(&params, &shared);
        assert!((slow - normal).abs() < 2.0, "{normal} and {slow}");
    }

    #[test]
    fn a_moved_master_does_not_make_it_louder() {
        for seed in 0..6 {
            let (params, shared) = (ParamStore::default(), SharedState::default());
            params.change(ParamId::MASTER, 0.05);
            params.change(ParamId::macro_knob(0), 1.0);
            let source = soundify_dsp::ModSource::Macro(0);
            shared.matrix().edit(|all| {
                let mut a = crate::Assignment::new(source, ParamId::MASTER);
                a.depth = 0.6;
                all.push(a);
            });
            let (_, before) = heard_once_started(&params, &shared);
            vary(&params, &shared, seed, 0.9);
            let (_, after) = heard_once_started(&params, &shared);
            assert!(after < before + 2.0, "{seed}: {before} to {after}");
        }
    }

    #[test]
    fn tame_variations_stay_near_and_keep_pitch() {
        let (params, shared) = (ParamStore::default(), SharedState::default());
        vary(&params, &shared, 3, 0.25);
        let mut changed = 0;
        for id in ParamId::all().filter(|id| *id != ParamId::MASTER) {
            let way = (params.get(id) - id.spec().default).abs();
            assert!(way < 0.11, "{}", id.spec().key);
            changed += u32::from(way > 0.0);
        }
        assert!(changed > 20);
        for id in [ParamId::SUB_LEVEL, ParamId::FILTER_ENABLED] {
            assert_eq!(params.get(id), id.spec().default);
        }
    }

    #[test]
    fn all_groups_exist() {
        for group in TOGETHER.into_iter().flatten() {
            assert!(
                ParamId::all().any(|id| id.spec().group == *group),
                "{group}"
            );
        }
    }
}
