//! The parameters of the effects: one row each, from its name to the setting it changes.

use soundify_dsp::{
    EffectSettings, SplitSettings, BAND_TYPES, CHAIN_NAMES, DELAY_MODES, DISTORTION_TYPES, EFFECTS,
    EFFECT_NAMES, MAX_COPIES, OUTPUTS, REVERB_TYPES, SHIFTER_MODES, SIDE_CHAINS, SPLIT_MODES,
};

use crate::params::{ParamSpec, SYNC_NAMES, SYNC_RATES};
use crate::value::{Curve, Format};

/// The effects in the keys of their parameters. Saved sounds contain them, so they stay even if
/// an effect gets another name.
const EFFECT_KEYS: [&str; EFFECTS] = [
    "hyper",
    "distortion",
    "flanger",
    "phaser",
    "chorus",
    "delay",
    "compressor",
    "reverb",
    "eq",
    "shifter",
    "utility",
    "convolver",
];

/// When a parameter does something, and the interface shows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Shown {
    Always,
    /// While the effect follows the tempo.
    Synced,
    /// While it does not.
    Free,
    /// While it works on several bands.
    Bands,
}

/// One parameter of an effect.
#[derive(Clone, Copy)]
pub(crate) struct Row {
    /// Place of the effect in [`EFFECT_NAMES`].
    pub effect: usize,
    key: &'static str,
    name: &'static str,
    label: &'static str,
    curve: Curve,
    format: Format,
    /// A real value.
    default: f32,
    /// Writes a real value into the settings.
    pub set: fn(&mut EffectSettings, f32),
    pub shown: Shown,
}

const fn steps(min: i32, max: i32) -> Curve {
    Curve::Steps { min, max }
}
const fn hertz(min: f32, max: f32) -> Curve {
    Curve::Exponential { min, max }
}
const fn gain(min: f32, max: f32) -> Curve {
    Curve::Exponential { min, max }
}
const fn seconds(max: f32) -> Curve {
    Curve::Power { max, exponent: 3.0 }
}
const AMOUNT: Curve = Curve::Linear { min: 0.0, max: 1.0 };
/// Loudness from silence to 6 dB up.
const LEVEL: Curve = Curve::Power {
    max: 2.0,
    exponent: 3.0,
};
const SWITCH: Curve = steps(0, 1);
const SPEED: Curve = hertz(0.02, 20.0);
const ROUNDS: Curve = steps(0, SYNC_NAMES.len() as i32 - 1);
/// 24 dB down to 24 dB up.
const BAND_GAIN: Curve = gain(0.063_095_73, 15.848_932);
/// A choice that keeps places for later names, because the curve can never change.
const KEPT: Curve = steps(0, 15);

fn beats(place: f32) -> f32 {
    SYNC_RATES.get(place as usize).map_or(1.0, |r| r.1)
}

#[allow(clippy::too_many_arguments)]
const fn row(
    effect: usize,
    key: &'static str,
    name: &'static str,
    label: &'static str,
    curve: Curve,
    format: Format,
    default: f32,
    set: fn(&mut EffectSettings, f32),
) -> Row {
    Row {
        effect,
        key,
        name,
        label,
        curve,
        format,
        default,
        set,
        shown: Shown::Always,
    }
}

impl Row {
    const fn only(self, shown: Shown) -> Self {
        Self { shown, ..self }
    }

    /// Its description in one of the effect chains.
    pub fn spec(&self, chain: usize) -> ParamSpec {
        let effect = EFFECT_NAMES[self.effect];
        let (key, name) = chain_prefix(chain);
        ParamSpec {
            key: format!("fx_{key}{}_{}", EFFECT_KEYS[self.effect], self.key),
            name: format!("{name}{effect} {}", self.name),
            label: self.label,
            group: match chain.checked_sub(1).and_then(|side| SIDE_GROUPS.get(side)) {
                Some(groups) => groups[self.effect],
                None => effect,
            },
            curve: self.curve,
            format: self.format,
            default: self.curve.position(self.default),
        }
    }

    /// Switches and choices cannot be modulated.
    pub fn can_be_modulated(&self) -> bool {
        !matches!(self.format, Format::Switch | Format::Choice(_))
    }
}

/// Those of the first nine effects. Later ones stand in [`LATER_ROWS`].
#[rustfmt::skip]
pub(crate) const ROWS: [Row; 77] = [
    // Hyper
    row(0, "enabled", "On", "ON", SWITCH, Format::Switch, 0.0, |e, v| e.enabled[0] = v >= 0.5),
    row(0, "rate", "Rate", "RATE", SPEED, Format::Hertz, 1.0, |e, v| e.hyper.rate = v),
    row(0, "detune", "Detune", "DETUNE", AMOUNT, Format::Percent, 0.25, |e, v| e.hyper.detune = v),
    row(0, "copies", "Voices", "VOICES", steps(0, MAX_COPIES as i32), Format::Count, 4.0, |e, v| e.hyper.copies = v as usize),
    row(0, "mix", "Mix", "MIX", AMOUNT, Format::Percent, 0.5, |e, v| e.hyper.mix = v),
    row(0, "size", "Dimension Size", "DIM SIZE", AMOUNT, Format::Percent, 0.5, |e, v| e.hyper.size = v),
    row(0, "dimension", "Dimension Mix", "DIM MIX", AMOUNT, Format::Percent, 0.3, |e, v| e.hyper.dimension = v),
    // Distortion
    row(1, "enabled", "On", "ON", SWITCH, Format::Switch, 0.0, |e, v| e.enabled[1] = v >= 0.5),
    row(1, "type", "Type", "TYPE", KEPT, Format::Choice(&DISTORTION_TYPES), 0.0, |e, v| e.distortion.kind = v as usize),
    row(1, "drive", "Drive", "DRIVE", AMOUNT, Format::Percent, 0.25, |e, v| e.distortion.drive = v),
    row(1, "tone", "Tone", "TONE", hertz(200.0, 20_000.0), Format::Hertz, 20000.0, |e, v| e.distortion.tone = v),
    row(1, "mix", "Mix", "MIX", AMOUNT, Format::Percent, 1.0, |e, v| e.distortion.mix = v),
    // Flanger
    row(2, "enabled", "On", "ON", SWITCH, Format::Switch, 0.0, |e, v| e.enabled[2] = v >= 0.5),
    row(2, "sync", "Tempo Sync", "SYNC", SWITCH, Format::Switch, 0.0, |e, v| e.flanger.speed.synced = v >= 0.5),
    row(2, "rate", "Rate", "RATE", SPEED, Format::Hertz, 0.5, |e, v| e.flanger.speed.hertz = v).only(Shown::Free),
    row(2, "sync_rate", "Synced Rate", "RATE", ROUNDS, Format::Choice(&SYNC_NAMES), 3.0, |e, v| e.flanger.speed.beats = beats(v)).only(Shown::Synced),
    row(2, "depth", "Depth", "DEPTH", AMOUNT, Format::Percent, 0.5, |e, v| e.flanger.depth = v),
    row(2, "feedback", "Feedback", "FEED", AMOUNT, Format::Percent, 0.5, |e, v| e.flanger.feedback = v),
    row(2, "phase", "Stereo Phase", "PHASE", AMOUNT, Format::Percent, 0.5, |e, v| e.flanger.phase = v),
    row(2, "mix", "Mix", "MIX", AMOUNT, Format::Percent, 0.5, |e, v| e.flanger.mix = v),
    // Phaser
    row(3, "enabled", "On", "ON", SWITCH, Format::Switch, 0.0, |e, v| e.enabled[3] = v >= 0.5),
    row(3, "sync", "Tempo Sync", "SYNC", SWITCH, Format::Switch, 0.0, |e, v| e.phaser.speed.synced = v >= 0.5),
    row(3, "rate", "Rate", "RATE", SPEED, Format::Hertz, 0.5, |e, v| e.phaser.speed.hertz = v).only(Shown::Free),
    row(3, "sync_rate", "Synced Rate", "RATE", ROUNDS, Format::Choice(&SYNC_NAMES), 3.0, |e, v| e.phaser.speed.beats = beats(v)).only(Shown::Synced),
    row(3, "depth", "Depth", "DEPTH", AMOUNT, Format::Percent, 0.5, |e, v| e.phaser.depth = v),
    row(3, "frequency", "Frequency", "FREQ", hertz(20.0, 18_000.0), Format::Hertz, 800.0, |e, v| e.phaser.frequency = v),
    row(3, "feedback", "Feedback", "FEED", AMOUNT, Format::Percent, 0.5, |e, v| e.phaser.feedback = v),
    row(3, "phase", "Stereo Phase", "PHASE", AMOUNT, Format::Percent, 0.5, |e, v| e.phaser.phase = v),
    row(3, "mix", "Mix", "MIX", AMOUNT, Format::Percent, 0.5, |e, v| e.phaser.mix = v),
    // Chorus
    row(4, "enabled", "On", "ON", SWITCH, Format::Switch, 0.0, |e, v| e.enabled[4] = v >= 0.5),
    row(4, "sync", "Tempo Sync", "SYNC", SWITCH, Format::Switch, 0.0, |e, v| e.chorus.speed.synced = v >= 0.5),
    row(4, "rate", "Rate", "RATE", SPEED, Format::Hertz, 0.5, |e, v| e.chorus.speed.hertz = v).only(Shown::Free),
    row(4, "sync_rate", "Synced Rate", "RATE", ROUNDS, Format::Choice(&SYNC_NAMES), 3.0, |e, v| e.chorus.speed.beats = beats(v)).only(Shown::Synced),
    row(4, "delay", "Delay", "DELAY", Curve::Linear { min: 0.001, max: 0.03 }, Format::Seconds, 0.008, |e, v| e.chorus.delay = v),
    row(4, "depth", "Depth", "DEPTH", AMOUNT, Format::Percent, 0.3, |e, v| e.chorus.depth = v),
    row(4, "feedback", "Feedback", "FEED", AMOUNT, Format::Percent, 0.0, |e, v| e.chorus.feedback = v),
    row(4, "high_cut", "High Cut", "HI CUT", hertz(200.0, 20_000.0), Format::Hertz, 12000.0, |e, v| e.chorus.high_cut = v),
    row(4, "mix", "Mix", "MIX", AMOUNT, Format::Percent, 0.5, |e, v| e.chorus.mix = v),
    // Delay
    row(5, "enabled", "On", "ON", SWITCH, Format::Switch, 0.0, |e, v| e.enabled[5] = v >= 0.5),
    row(5, "mode", "Mode", "MODE", KEPT, Format::Choice(&DELAY_MODES), 0.0, |e, v| e.delay.mode = v as usize),
    row(5, "sync", "Tempo Sync", "SYNC", SWITCH, Format::Switch, 1.0, |e, v| e.delay.synced = v >= 0.5),
    row(5, "time_left", "Time Left", "LEFT", seconds(2.0), Format::Seconds, 0.375, |e, v| e.delay.seconds[0] = v).only(Shown::Free),
    row(5, "sync_left", "Synced Time Left", "LEFT", ROUNDS, Format::Choice(&SYNC_NAMES), 8.0, |e, v| e.delay.beats[0] = beats(v)).only(Shown::Synced),
    row(5, "time_right", "Time Right", "RIGHT", seconds(2.0), Format::Seconds, 0.375, |e, v| e.delay.seconds[1] = v).only(Shown::Free),
    row(5, "sync_right", "Synced Time Right", "RIGHT", ROUNDS, Format::Choice(&SYNC_NAMES), 8.0, |e, v| e.delay.beats[1] = beats(v)).only(Shown::Synced),
    row(5, "feedback", "Feedback", "FEED", AMOUNT, Format::Percent, 0.4, |e, v| e.delay.feedback = v),
    row(5, "frequency", "Filter Frequency", "FREQ", hertz(40.0, 18_000.0), Format::Hertz, 1000.0, |e, v| e.delay.frequency = v),
    row(5, "width", "Filter Width", "WIDTH", AMOUNT, Format::Percent, 0.6, |e, v| e.delay.width = v),
    row(5, "mix", "Mix", "MIX", AMOUNT, Format::Percent, 0.3, |e, v| e.delay.mix = v),
    // Compressor
    row(6, "enabled", "On", "ON", SWITCH, Format::Switch, 0.0, |e, v| e.enabled[6] = v >= 0.5),
    row(6, "multiband", "Multiband", "MULTI", SWITCH, Format::Switch, 0.0, |e, v| e.compressor.multiband = v >= 0.5),
    row(6, "threshold", "Threshold", "THRESH", gain(0.001, 1.0), Format::Decibels, 0.125, |e, v| e.compressor.threshold = v),
    row(6, "ratio", "Ratio", "RATIO", gain(1.0, 100.0), Format::Ratio, 4.0, |e, v| e.compressor.ratio = v),
    row(6, "attack", "Attack", "ATTACK", seconds(1.0), Format::Seconds, 0.01, |e, v| e.compressor.attack = v),
    row(6, "release", "Release", "RELEASE", seconds(1.0), Format::Seconds, 0.1, |e, v| e.compressor.release = v),
    row(6, "gain", "Gain", "GAIN", gain(1.0, 31.622_776), Format::Decibels, 1.0, |e, v| e.compressor.gain = v),
    row(6, "low_gain", "Low Gain", "LOW", BAND_GAIN, Format::Decibels, 1.0, |e, v| e.compressor.bands[0] = v).only(Shown::Bands),
    row(6, "middle_gain", "Middle Gain", "MID", BAND_GAIN, Format::Decibels, 1.0, |e, v| e.compressor.bands[1] = v).only(Shown::Bands),
    row(6, "high_gain", "High Gain", "HIGH", BAND_GAIN, Format::Decibels, 1.0, |e, v| e.compressor.bands[2] = v).only(Shown::Bands),
    row(6, "mix", "Mix", "MIX", AMOUNT, Format::Percent, 1.0, |e, v| e.compressor.mix = v),
    // Reverb
    row(7, "enabled", "On", "ON", SWITCH, Format::Switch, 0.0, |e, v| e.enabled[7] = v >= 0.5),
    row(7, "size", "Size", "SIZE", AMOUNT, Format::Percent, 0.5, |e, v| e.reverb.size = v),
    row(7, "decay", "Decay", "DECAY", gain(0.2, 20.0), Format::Seconds, 2.0, |e, v| e.reverb.decay = v),
    row(7, "pre_delay", "Pre-Delay", "PRE", seconds(0.25), Format::Seconds, 0.01, |e, v| e.reverb.wait = v),
    row(7, "low_cut", "Low Cut", "LO CUT", hertz(20.0, 2_000.0), Format::Hertz, 100.0, |e, v| e.reverb.low_cut = v),
    row(7, "high_cut", "High Cut", "HI CUT", hertz(500.0, 20_000.0), Format::Hertz, 8000.0, |e, v| e.reverb.high_cut = v),
    row(7, "width", "Width", "WIDTH", AMOUNT, Format::Percent, 1.0, |e, v| e.reverb.width = v),
    row(7, "mix", "Mix", "MIX", AMOUNT, Format::Percent, 0.25, |e, v| e.reverb.mix = v),
    // EQ
    row(8, "enabled", "On", "ON", SWITCH, Format::Switch, 0.0, |e, v| e.enabled[8] = v >= 0.5),
    row(8, "low_type", "Low Type", "LOW", KEPT, Format::Choice(&BAND_TYPES), 0.0, |e, v| e.equalizer.bands[0].kind = v as usize),
    row(8, "low_frequency", "Low Frequency", "FREQ", hertz(20.0, 20_000.0), Format::Hertz, 200.0, |e, v| e.equalizer.bands[0].frequency = v),
    row(8, "low_q", "Low Q", "Q", AMOUNT, Format::Percent, 0.2, |e, v| e.equalizer.bands[0].quality = v),
    row(8, "low_gain", "Low Gain", "GAIN", BAND_GAIN, Format::Decibels, 1.0, |e, v| e.equalizer.bands[0].gain = v),
    row(8, "high_type", "High Type", "HIGH", KEPT, Format::Choice(&BAND_TYPES), 0.0, |e, v| e.equalizer.bands[1].kind = v as usize),
    row(8, "high_frequency", "High Frequency", "FREQ", hertz(20.0, 20_000.0), Format::Hertz, 4000.0, |e, v| e.equalizer.bands[1].frequency = v),
    row(8, "high_q", "High Q", "Q", AMOUNT, Format::Percent, 0.2, |e, v| e.equalizer.bands[1].quality = v),
    row(8, "high_gain", "High Gain", "GAIN", BAND_GAIN, Format::Decibels, 1.0, |e, v| e.equalizer.bands[1].gain = v),
];

/// What came later. FX 1 and FX 2 have everything up to here, and stand behind it in the list:
/// once released, further rows need a table of their own at the end.
#[rustfmt::skip]
pub(crate) const LATER_ROWS: [Row; 21] = [
    row(7, "type", "Type", "TYPE", KEPT, Format::Choice(&REVERB_TYPES), 0.0, |e, v| e.reverb.kind = v as usize),
    // Shifter
    row(9, "enabled", "On", "ON", SWITCH, Format::Switch, 0.0, |e, v| e.enabled[9] = v >= 0.5),
    row(9, "mode", "Direction", "DIRECTION", KEPT, Format::Choice(&SHIFTER_MODES), 0.0, |e, v| e.shifter.mode = v as usize),
    row(9, "shift", "Shift", "SHIFT", Curve::Power { max: 5_000.0, exponent: 4.0 }, Format::Hertz, 5.0, |e, v| e.shifter.shift = v),
    row(9, "feedback", "Feedback", "FEED", AMOUNT, Format::Percent, 0.0, |e, v| e.shifter.feedback = v),
    row(9, "delay", "Feedback Delay", "DELAY", seconds(0.5), Format::Seconds, 0.01, |e, v| e.shifter.delay = v),
    row(9, "mix", "Mix", "MIX", AMOUNT, Format::Percent, 0.5, |e, v| e.shifter.mix = v),
    // Utility
    row(10, "enabled", "On", "ON", SWITCH, Format::Switch, 0.0, |e, v| e.enabled[10] = v >= 0.5),
    row(10, "invert_left", "Invert Left", "INV L", SWITCH, Format::Switch, 0.0, |e, v| e.utility.invert[0] = v >= 0.5),
    row(10, "invert_right", "Invert Right", "INV R", SWITCH, Format::Switch, 0.0, |e, v| e.utility.invert[1] = v >= 0.5),
    row(10, "gain", "Gain", "GAIN", gain(0.001, 15.848_932), Format::Decibels, 1.0, |e, v| e.utility.gain = v),
    row(10, "pan", "Pan", "PAN", Curve::Linear { min: -1.0, max: 1.0 }, Format::Pan, 0.0, |e, v| e.utility.pan = v),
    row(10, "width", "Width", "WIDTH", Curve::Linear { min: 0.0, max: 2.0 }, Format::Percent, 1.0, |e, v| e.utility.width = v),
    row(10, "bass_mono", "Bass Mono", "BASS MONO", hertz(20.0, 500.0), Format::Hertz, 20.0, |e, v| e.utility.bass_mono = v),
    // Convolver. Its room is no parameter: see `own_room`.
    row(11, "enabled", "On", "ON", SWITCH, Format::Switch, 0.0, |e, v| e.enabled[11] = v >= 0.5),
    row(11, "length", "Length", "LENGTH", AMOUNT, Format::Percent, 1.0, |e, v| e.convolver.length = v),
    row(11, "pre_delay", "Pre Delay", "PRE", seconds(0.25), Format::Seconds, 0.0, |e, v| e.convolver.wait = v),
    row(11, "low_cut", "Low Cut", "LO CUT", hertz(20.0, 2_000.0), Format::Hertz, 100.0, |e, v| e.convolver.low_cut = v),
    row(11, "high_cut", "High Cut", "HI CUT", hertz(200.0, 20_000.0), Format::Hertz, 12_000.0, |e, v| e.convolver.high_cut = v),
    row(11, "width", "Width", "WIDTH", AMOUNT, Format::Percent, 1.0, |e, v| e.convolver.width = v),
    row(11, "mix", "Mix", "MIX", AMOUNT, Format::Percent, 0.25, |e, v| e.convolver.mix = v),
];

/// Sections of the parameters of FX 1 and FX 2: like the effects, with the chain in front.
const SIDE_GROUPS: [[&str; EFFECTS]; SIDE_CHAINS] = [
    [
        "FX 1 Hyper",
        "FX 1 Distortion",
        "FX 1 Flanger",
        "FX 1 Phaser",
        "FX 1 Chorus",
        "FX 1 Delay",
        "FX 1 Compressor",
        "FX 1 Reverb",
        "FX 1 EQ",
        "FX 1 Shifter",
        "FX 1 Utility",
        "FX 1 Convolver",
    ],
    [
        "FX 2 Hyper",
        "FX 2 Distortion",
        "FX 2 Flanger",
        "FX 2 Phaser",
        "FX 2 Chorus",
        "FX 2 Delay",
        "FX 2 Compressor",
        "FX 2 Reverb",
        "FX 2 EQ",
        "FX 2 Shifter",
        "FX 2 Utility",
        "FX 2 Convolver",
    ],
];

/// What stands in front of keys and names of a chain; nothing for the main one.
fn chain_prefix(chain: usize) -> (String, String) {
    match chain {
        0 => Default::default(),
        _ => (format!("{chain}_"), format!("FX {chain} ")),
    }
}

/// Loudness at the end of FX 1 or FX 2, and the switch into the main chain.
pub(crate) fn end_specs(chain: usize) -> [ParamSpec; 2] {
    let (key, name) = chain_prefix(chain);
    let group = CHAIN_NAMES[chain];
    [
        ParamSpec {
            key: format!("fx_{key}level"),
            name: format!("{name}Level"),
            label: "LEVEL",
            group,
            curve: LEVEL,
            format: Format::Decibels,
            default: LEVEL.position(1.0),
        },
        ParamSpec {
            key: format!("fx_{key}into_main"),
            name: format!("{name}Into Main"),
            label: "INTO MAIN",
            group,
            curve: SWITCH,
            format: Format::Switch,
            default: 0.0,
        },
    ]
}

/// The splitter in front of the main chain: its mode and where the bands meet.
pub(crate) fn split_specs() -> [ParamSpec; 3] {
    let split = SplitSettings::default();
    let spec = |key: &str, name: &str, label, curve: Curve, format, value| ParamSpec {
        key: format!("fx_split{key}"),
        name: format!("Split{name}"),
        label,
        group: "Split",
        curve,
        format,
        default: curve.position(value),
    };
    let bands = hertz(20.0, 18_000.0);
    [
        spec("", "", "SPLIT", KEPT, Format::Choice(&SPLIT_MODES), 0.0),
        spec("_low", " Low", "LOW", bands, Format::Hertz, split.hertz[0]),
        spec(
            "_high",
            " High",
            "HIGH",
            bands,
            Format::Hertz,
            split.hertz[1],
        ),
    ]
}

/// The effect chain that a source or a filter goes to.
pub(crate) fn output_spec(place: usize) -> ParamSpec {
    const NAMES: [(&str, &str); OUTPUTS] = [
        ("osc_a", "Osc A"),
        ("osc_b", "Osc B"),
        ("sub", "Sub"),
        ("noise", "Noise"),
        ("osc_c", "Osc C"),
        ("filter", "Filter 1"),
        ("filter_2", "Filter 2"),
    ];
    let (key, name) = NAMES[place];
    ParamSpec {
        key: format!("{key}_output"),
        name: format!("{name} Output"),
        label: "OUTPUT",
        group: "Outputs",
        curve: KEPT,
        format: Format::Choice(&CHAIN_NAMES),
        default: 0.0,
    }
}

/// Description of a place in the order of the effects of a chain.
pub(crate) fn slot_spec(chain: usize, place: usize) -> ParamSpec {
    let (key, name) = chain_prefix(chain);
    ParamSpec {
        key: format!("fx_{key}order_{}", place + 1),
        name: format!("{name}Effect {}", place + 1),
        label: "PLACE",
        group: "Effect Order",
        curve: KEPT,
        format: Format::Choice(&EFFECT_NAMES),
        default: KEPT.position(place as f32),
    }
}

const _: () = assert!(EFFECTS <= 16);
