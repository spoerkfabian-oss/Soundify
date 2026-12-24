//! The list of all parameters: the one place that defines their ids, names, ranges and
//! defaults. App, plugin and interface all read it.

use std::sync::LazyLock;

use soundify_dsp::{
    effect_order, EffectSettings, EnvelopeSettings, FilterSettings, LfoMode, LfoRate, Modulation,
    NoiseSettings, OscillatorSettings, Part, Patch, SubSettings, WarpMode, EFFECTS,
    EXTRA_ENVELOPES, FACTORY_NAMES, FILTER_SOURCES, FILTER_TYPES, LFO_COUNT, MACRO_COUNT,
    MAX_UNISON, NOISE_KINDS, OSCILLATOR_COUNT, SUB_SHAPES, WARP_MODES,
};

use crate::effect_params::{slot_spec, Shown, ROWS};
use crate::value::{Curve, Format};

/// A parameter, as its place in the list of all parameters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ParamId(usize);

/// The two wavetable oscillators.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[allow(missing_docs)]
pub enum Oscillator {
    A,
    B,
}

/// The parameters each oscillator has.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[allow(missing_docs)]
pub enum OscParam {
    Enabled,
    Table,
    Position,
    Warp,
    WarpAmount,
    Octave,
    Semitones,
    Fine,
    Unison,
    Detune,
    Blend,
    Width,
    Pan,
    Level,
    /// Plays the oscillator's own wavetable instead of the built-in one.
    OwnTable,
}

const OSC_PARAMS: [OscParam; 15] = [
    OscParam::Enabled,
    OscParam::Table,
    OscParam::Position,
    OscParam::Warp,
    OscParam::WarpAmount,
    OscParam::Octave,
    OscParam::Semitones,
    OscParam::Fine,
    OscParam::Unison,
    OscParam::Detune,
    OscParam::Blend,
    OscParam::Width,
    OscParam::Pan,
    OscParam::Level,
    OscParam::OwnTable,
];

const AFTER_OSCILLATORS: usize = OSCILLATOR_COUNT * OSC_PARAMS.len();

/// The sub oscillator has 4 parameters, the noise source 3.
const AFTER_SOURCES: usize = AFTER_OSCILLATORS + 7;
/// Volume envelope, master, bend range and filter.
const AFTER_FILTER: usize = AFTER_SOURCES + 16;
const AFTER_ENVELOPES: usize = AFTER_FILTER + 4 * EXTRA_ENVELOPES;
const AFTER_LFOS: usize = AFTER_ENVELOPES + 4 * LFO_COUNT;
const AFTER_MACROS: usize = AFTER_LFOS + MACRO_COUNT;
const AFTER_EFFECTS: usize = AFTER_MACROS + ROWS.len();
const AFTER_ORDER: usize = AFTER_EFFECTS + EFFECTS;

/// Everything there is to know about a parameter except its current value.
#[derive(Debug, Clone, PartialEq)]
pub struct ParamSpec {
    /// Name in saved sounds and DAW projects. Never change it, nor `curve`: old projects
    /// would sound different.
    pub key: String,
    /// Full name, as a DAW shows it.
    pub name: String,
    /// Short name under the knob.
    pub label: &'static str,
    /// Section it belongs to.
    pub group: &'static str,
    /// Knob position to value.
    pub curve: Curve,
    /// Value to text.
    pub format: Format,
    /// Default knob position.
    pub default: f32,
}

impl ParamSpec {
    /// Text for a knob position.
    pub fn text(&self, position: f32) -> String {
        self.format.text(self.curve.value(position))
    }

    /// Knob position for a typed text, if it makes sense.
    pub fn parse(&self, text: &str) -> Option<f32> {
        let value = self.format.parse(text)?;
        value.is_finite().then(|| self.curve.position(value))
    }
}

static SPECS: LazyLock<Vec<ParamSpec>> = LazyLock::new(|| {
    let mut specs = Vec::with_capacity(ParamId::COUNT);
    specs.extend(OSC_PARAMS.map(|p| oscillator_spec(Oscillator::A, p)));
    specs.extend(OSC_PARAMS.map(|p| oscillator_spec(Oscillator::B, p)));
    let last = |names: &[&str]| names.len() as i32 - 1;
    let steps = |min, max| Curve::Steps { min, max };
    for (key, name, label, group, curve, format, default) in [
        (
            "sub_enabled",
            "Sub On",
            "ON",
            SUB,
            steps(0, 1),
            Format::Switch,
            0.0,
        ),
        (
            "sub_shape",
            "Sub Shape",
            "SHAPE",
            SUB,
            steps(0, last(&SUB_SHAPES)),
            Format::Choice(&SUB_SHAPES),
            0.0,
        ),
        (
            "sub_octave",
            "Sub Octave",
            "OCT",
            SUB,
            steps(-4, 4),
            Format::Octaves,
            -1.0,
        ),
        (
            "sub_level",
            "Sub Level",
            "LEVEL",
            SUB,
            LEVEL,
            Format::Decibels,
            0.75,
        ),
        (
            "noise_enabled",
            "Noise On",
            "ON",
            NOISE,
            steps(0, 1),
            Format::Switch,
            0.0,
        ),
        (
            "noise_kind",
            "Noise Type",
            "TYPE",
            NOISE,
            steps(0, last(&NOISE_KINDS)),
            Format::Choice(&NOISE_KINDS),
            0.0,
        ),
        (
            "noise_level",
            "Noise Level",
            "LEVEL",
            NOISE,
            LEVEL,
            Format::Decibels,
            0.25,
        ),
    ] {
        specs.push(spec(
            key.into(),
            name.into(),
            label,
            group,
            curve,
            format,
            default,
        ));
    }
    let time = |max| Curve::Power { max, exponent: 3.0 };
    for (key, label, curve, format, default) in [
        ("amp_attack", "ATTACK", time(10.0), Format::Seconds, 0.003),
        ("amp_decay", "DECAY", time(10.0), Format::Seconds, 0.6),
        ("amp_sustain", "SUSTAIN", LEVEL, Format::Decibels, 0.6),
        ("amp_release", "RELEASE", time(10.0), Format::Seconds, 0.25),
    ] {
        let word = &label[1..].to_lowercase();
        let name = format!("Amp {}{word}", &label[..1]);
        specs.push(spec(
            key.into(),
            name,
            label,
            "Amp Envelope",
            curve,
            format,
            default,
        ));
    }
    let master = Curve::Power {
        max: 2.0,
        exponent: 2.0,
    };
    specs.push(spec(
        "master".into(),
        "Master".into(),
        "MASTER",
        "Master",
        master,
        Format::Decibels,
        1.0,
    ));
    specs.push(spec(
        "bend_range".into(),
        "Pitch Bend Range".into(),
        "BEND",
        "Master",
        steps(0, 24),
        Format::Semitones,
        2.0,
    ));
    // After the others, because they came later.
    let cutoff = Curve::Exponential {
        min: 20.0,
        max: 20_000.0,
    };
    let types = steps(0, last(&FILTER_TYPES));
    let (amount, switch) = (Curve::Linear { min: 0.0, max: 1.0 }, steps(0, 1));
    for (key, name, label, curve, format, default) in [
        ("enabled", "On", "ON", switch, Format::Switch, 0.0),
        (
            "type",
            "Type",
            "TYPE",
            types,
            Format::Choice(&FILTER_TYPES),
            1.0,
        ),
        ("cutoff", "Cutoff", "CUTOFF", cutoff, Format::Hertz, 1_000.0),
        (
            "resonance",
            "Resonance",
            "RES",
            amount,
            Format::Percent,
            0.0,
        ),
        ("drive", "Drive", "DRIVE", amount, Format::Percent, 0.0),
        (
            "key_tracking",
            "Key Tracking",
            "KEYS",
            amount,
            Format::Percent,
            0.0,
        ),
        ("osc_a", "Osc A", "A", switch, Format::Switch, 1.0),
        ("osc_b", "Osc B", "B", switch, Format::Switch, 1.0),
        ("sub", "Sub", "SUB", switch, Format::Switch, 1.0),
        ("noise", "Noise", "NOISE", switch, Format::Switch, 1.0),
    ] {
        specs.push(spec(
            format!("filter_{key}"),
            format!("Filter {name}"),
            label,
            "Filter",
            curve,
            format,
            default,
        ));
    }
    for (number, group) in (2..).zip(ENVELOPES) {
        for (key, label, curve, format, default) in [
            ("attack", "ATTACK", time(10.0), Format::Seconds, 0.003),
            ("decay", "DECAY", time(10.0), Format::Seconds, 0.6),
            ("sustain", "SUSTAIN", amount, Format::Percent, 0.0),
            ("release", "RELEASE", time(10.0), Format::Seconds, 0.25),
        ] {
            let word = &label[1..].to_lowercase();
            specs.push(spec(
                format!("env_{number}_{key}"),
                format!("{group} {}{word}", &label[..1]),
                label,
                group,
                curve,
                format,
                default,
            ));
        }
    }
    let rate = Curve::Exponential {
        min: 0.02,
        max: 40.0,
    };
    let sync_rate = steps(0, last(&SYNC_NAMES));
    let mode = steps(0, last(&LFO_MODES));
    for (number, group) in (1..).zip(LFOS) {
        for (key, name, label, curve, format, default) in [
            ("rate", "Rate", "RATE", rate, Format::Hertz, 2.0),
            ("sync", "Tempo Sync", "SYNC", switch, Format::Switch, 1.0),
            (
                "sync_rate",
                "Synced Rate",
                "RATE",
                sync_rate,
                Format::Choice(&SYNC_NAMES),
                8.0,
            ),
            (
                "mode",
                "Mode",
                "MODE",
                mode,
                Format::Choice(&LFO_MODES),
                1.0,
            ),
        ] {
            specs.push(spec(
                format!("lfo_{number}_{key}"),
                format!("{group} {name}"),
                label,
                group,
                curve,
                format,
                default,
            ));
        }
    }
    for (number, label) in (1..).zip(MACROS) {
        specs.push(spec(
            format!("macro_{number}"),
            format!("Macro {number}"),
            label,
            "Macros",
            amount,
            Format::Percent,
            0.0,
        ));
    }
    specs.extend(ROWS.iter().map(|row| row.spec()));
    specs.extend((0..EFFECTS).map(slot_spec));
    specs
});

const ENVELOPES: [&str; EXTRA_ENVELOPES] = ["Env 2", "Env 3"];
const LFOS: [&str; LFO_COUNT] = ["LFO 1", "LFO 2", "LFO 3", "LFO 4"];
const MACROS: [&str; MACRO_COUNT] = ["MACRO 1", "MACRO 2", "MACRO 3", "MACRO 4"];
const SUB: &str = "Sub";
const NOISE: &str = "Noise";

/// Gain knobs: most of the way is spent on the loud, useful part.
const LEVEL: Curve = Curve::Power {
    max: 1.0,
    exponent: 2.0,
};

/// `default` is a real value, not a knob position.
fn spec(
    key: String,
    name: String,
    label: &'static str,
    group: &'static str,
    curve: Curve,
    format: Format,
    default: f32,
) -> ParamSpec {
    ParamSpec {
        key,
        name,
        label,
        group,
        curve,
        format,
        default: curve.position(default),
    }
}

fn oscillator_spec(oscillator: Oscillator, param: OscParam) -> ParamSpec {
    let steps = |min, max| Curve::Steps { min, max };
    let linear = |min, max| Curve::Linear { min, max };
    let is_a = oscillator == Oscillator::A;
    let unison = MAX_UNISON as i32;
    let last_table = FACTORY_NAMES.len() as i32 - 1;
    // The start sound: a saw-like unison from A alone.
    let (key, name, label, curve, format, default) = match param {
        OscParam::Enabled => {
            let default = if is_a { 1.0 } else { 0.0 };
            ("enabled", "On", "ON", steps(0, 1), Format::Switch, default)
        }
        OscParam::Table => {
            let default = if is_a { 0.0 } else { 1.0 };
            (
                "table",
                "Wavetable",
                "TABLE",
                steps(0, last_table),
                Format::Choice(&FACTORY_NAMES),
                default,
            )
        }
        OscParam::OwnTable => (
            "own_table",
            "Own Wavetable",
            "OWN",
            steps(0, 1),
            Format::Switch,
            0.0,
        ),
        OscParam::Position => (
            "position",
            "WT Position",
            "WT POS",
            linear(0.0, 1.0),
            Format::Percent,
            if is_a { 2.0 / 3.0 } else { 0.0 },
        ),
        OscParam::Warp => (
            "warp",
            "Warp Mode",
            "WARP",
            steps(0, WARP_MODES.len() as i32 - 1),
            Format::Choice(&WARP_MODES),
            0.0,
        ),
        OscParam::WarpAmount => (
            "warp_amount",
            "Warp Amount",
            "AMOUNT",
            linear(0.0, 1.0),
            Format::Percent,
            0.0,
        ),
        OscParam::Octave => (
            "octave",
            "Octave",
            "OCT",
            steps(-4, 4),
            Format::Octaves,
            0.0,
        ),
        OscParam::Semitones => (
            "semitones",
            "Semitones",
            "SEMI",
            steps(-12, 12),
            Format::Semitones,
            0.0,
        ),
        OscParam::Fine => (
            "fine",
            "Fine",
            "FINE",
            linear(-100.0, 100.0),
            Format::Cents,
            0.0,
        ),
        OscParam::Unison => (
            "unison",
            "Unison",
            "UNISON",
            steps(1, unison),
            Format::Count,
            if is_a { 5.0 } else { 1.0 },
        ),
        OscParam::Detune => {
            let curve = Curve::Power {
                max: 100.0,
                exponent: 2.0,
            };
            ("detune", "Detune", "DETUNE", curve, Format::Cents, 14.0)
        }
        OscParam::Blend => (
            "blend",
            "Blend",
            "BLEND",
            linear(0.0, 1.0),
            Format::Percent,
            0.75,
        ),
        OscParam::Width => (
            "width",
            "Width",
            "WIDTH",
            linear(0.0, 1.0),
            Format::Percent,
            0.8,
        ),
        OscParam::Pan => ("pan", "Pan", "PAN", linear(-1.0, 1.0), Format::Pan, 0.0),
        OscParam::Level => ("level", "Level", "LEVEL", LEVEL, Format::Decibels, 0.75),
    };
    let (key_prefix, name_prefix, group) = if is_a {
        ("osc_a", "A", "Oscillator A")
    } else {
        ("osc_b", "B", "Oscillator B")
    };
    spec(
        format!("{key_prefix}_{key}"),
        format!("{name_prefix} {name}"),
        label,
        group,
        curve,
        format,
        default,
    )
}

impl ParamId {
    /// Number of parameters.
    pub const COUNT: usize = AFTER_ORDER;
    /// Sub oscillator on or off.
    pub const SUB_ENABLED: Self = Self(AFTER_OSCILLATORS);
    /// Waveform of the sub oscillator.
    pub const SUB_SHAPE: Self = Self(AFTER_OSCILLATORS + 1);
    /// Octave of the sub oscillator.
    pub const SUB_OCTAVE: Self = Self(AFTER_OSCILLATORS + 2);
    /// Level of the sub oscillator.
    pub const SUB_LEVEL: Self = Self(AFTER_OSCILLATORS + 3);
    /// Noise on or off.
    pub const NOISE_ENABLED: Self = Self(AFTER_OSCILLATORS + 4);
    /// Kind of noise.
    pub const NOISE_KIND: Self = Self(AFTER_OSCILLATORS + 5);
    /// Level of the noise.
    pub const NOISE_LEVEL: Self = Self(AFTER_OSCILLATORS + 6);
    /// Attack time of the volume envelope.
    pub const AMP_ATTACK: Self = Self(AFTER_SOURCES);
    /// Decay time of the volume envelope.
    pub const AMP_DECAY: Self = Self(AFTER_SOURCES + 1);
    /// Sustain level of the volume envelope.
    pub const AMP_SUSTAIN: Self = Self(AFTER_SOURCES + 2);
    /// Release time of the volume envelope.
    pub const AMP_RELEASE: Self = Self(AFTER_SOURCES + 3);
    /// Output volume.
    pub const MASTER: Self = Self(AFTER_SOURCES + 4);
    /// How far pitch bend goes.
    pub const BEND_RANGE: Self = Self(AFTER_SOURCES + 5);
    /// Filter on or off.
    pub const FILTER_ENABLED: Self = Self(AFTER_SOURCES + 6);
    /// Kind and slope of the filter.
    pub const FILTER_TYPE: Self = Self(AFTER_SOURCES + 7);
    /// Cutoff frequency.
    pub const FILTER_CUTOFF: Self = Self(AFTER_SOURCES + 8);
    /// Peak at the cutoff frequency.
    pub const FILTER_RESONANCE: Self = Self(AFTER_SOURCES + 9);
    /// Distortion in front of the filter.
    pub const FILTER_DRIVE: Self = Self(AFTER_SOURCES + 10);
    /// How far the cutoff follows the keys.
    pub const FILTER_KEY_TRACKING: Self = Self(AFTER_SOURCES + 11);
    /// Which sources go through the filter: oscillators A and B, sub oscillator, noise.
    pub const FILTER_SOURCES: [Self; FILTER_SOURCES] = [
        Self(AFTER_SOURCES + 12),
        Self(AFTER_SOURCES + 13),
        Self(AFTER_SOURCES + 14),
        Self(AFTER_SOURCES + 15),
    ];

    /// A parameter of an oscillator.
    pub const fn osc(oscillator: Oscillator, param: OscParam) -> Self {
        Self(oscillator as usize * OSC_PARAMS.len() + param as usize)
    }

    /// Attack, decay, sustain and release of an envelope. The first one shapes the volume.
    pub fn envelope(number: usize) -> [Self; 4] {
        let first = match number {
            0 => AFTER_SOURCES,
            n => AFTER_FILTER + 4 * (n.min(EXTRA_ENVELOPES) - 1),
        };
        [0, 1, 2, 3].map(|i| Self(first + i))
    }

    /// The parameters of an LFO.
    pub fn lfo(number: usize) -> LfoParams {
        let first = AFTER_ENVELOPES + 4 * number.min(LFO_COUNT - 1);
        LfoParams {
            rate: Self(first),
            sync: Self(first + 1),
            sync_rate: Self(first + 2),
            mode: Self(first + 3),
        }
    }

    /// A macro knob.
    pub fn macro_knob(number: usize) -> Self {
        Self(AFTER_LFOS + number.min(MACRO_COUNT - 1))
    }

    /// The parameters of an effect, by its place in [`EFFECT_NAMES`](soundify_dsp::EFFECT_NAMES).
    /// The first one switches it on.
    pub fn effect(which: usize) -> impl Iterator<Item = Self> {
        let rows = ROWS.iter().enumerate();
        rows.filter(move |(_, row)| row.effect == which)
            .map(|(i, _)| Self(AFTER_MACROS + i))
    }

    /// A place in the order of the effects. It holds the number of an effect.
    pub fn effect_place(place: usize) -> Self {
        Self(AFTER_EFFECTS + place.min(EFFECTS - 1))
    }

    /// Whether a parameter of an effect does something at the moment. `effects` are the
    /// current settings.
    pub fn is_shown(self, effects: &EffectSettings) -> bool {
        let Some(row) = self.effect_row() else {
            return true;
        };
        let synced = match row.effect {
            2 => effects.flanger.speed.synced,
            3 => effects.phaser.speed.synced,
            4 => effects.chorus.speed.synced,
            _ => effects.delay.synced,
        };
        match row.shown {
            Shown::Always => true,
            Shown::Synced => synced,
            Shown::Free => !synced,
            Shown::Bands => effects.compressor.multiband,
        }
    }

    fn effect_row(self) -> Option<&'static crate::effect_params::Row> {
        static TABLE: &[crate::effect_params::Row] = &ROWS;
        TABLE.get(self.0.checked_sub(AFTER_MACROS)?)
    }

    /// The part of a note it belongs to if it can be modulated. Switches, tables, modes and
    /// what steers the modulation itself cannot.
    pub fn part(self) -> Option<Part> {
        Some(match self {
            Self::SUB_OCTAVE | Self::SUB_LEVEL => Part::Sub,
            Self::NOISE_LEVEL => Part::Noise,
            Self::AMP_ATTACK | Self::AMP_DECAY | Self::AMP_SUSTAIN | Self::AMP_RELEASE => Part::Amp,
            Self::MASTER => Part::Master,
            Self::FILTER_CUTOFF
            | Self::FILTER_RESONANCE
            | Self::FILTER_DRIVE
            | Self::FILTER_KEY_TRACKING => Part::Filter,
            Self(index) if index < AFTER_OSCILLATORS => {
                match OSC_PARAMS[index % OSC_PARAMS.len()] {
                    OscParam::Enabled
                    | OscParam::Table
                    | OscParam::OwnTable
                    | OscParam::Warp
                    | OscParam::Unison => return None,
                    _ => Part::Oscillator(index / OSC_PARAMS.len()),
                }
            }
            _ => {
                let row = self.effect_row()?;
                return row.can_be_modulated().then_some(Part::Effects);
            }
        })
    }

    /// All parameters in list order.
    pub fn all() -> impl Iterator<Item = Self> {
        (0..Self::COUNT).map(Self)
    }

    /// Place in the list, below [`ParamId::COUNT`].
    pub fn index(self) -> usize {
        self.0
    }

    /// Its description. The first call of the program builds the list, which allocates;
    /// [`Instrument::new`](crate::Instrument::new) does that before audio starts.
    pub fn spec(self) -> &'static ParamSpec {
        &SPECS[self.0]
    }
}

/// Lengths of a round of an LFO that follows the tempo, with quarter notes; "T" are triplets,
/// "D" dotted notes. The order is part of saved sounds: never change it.
pub(crate) const SYNC_RATES: [(&str, f32); 17] = [
    ("8 bars", 32.0),
    ("4 bars", 16.0),
    ("2 bars", 8.0),
    ("1 bar", 4.0),
    ("1/2 D", 3.0),
    ("1/2", 2.0),
    ("1/4 D", 1.5),
    ("1/2 T", 4.0 / 3.0),
    ("1/4", 1.0),
    ("1/8 D", 0.75),
    ("1/4 T", 2.0 / 3.0),
    ("1/8", 0.5),
    ("1/16 D", 0.375),
    ("1/8 T", 1.0 / 3.0),
    ("1/16", 0.25),
    ("1/16 T", 1.0 / 6.0),
    ("1/32", 0.125),
];
pub(crate) const SYNC_NAMES: [&str; SYNC_RATES.len()] = {
    let mut names = [""; SYNC_RATES.len()];
    let mut i = 0;
    while i < names.len() {
        names[i] = SYNC_RATES[i].0;
        i += 1;
    }
    names
};
/// Names of the LFO modes. The order is part of saved sounds: never change it.
const LFO_MODES: [&str; 3] = ["Free", "Trigger", "Envelope"];

/// The parameters of an LFO.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LfoParams {
    /// Rounds per second, when not following the tempo.
    pub rate: ParamId,
    /// Whether it follows the tempo.
    pub sync: ParamId,
    /// Length of a round, when following the tempo.
    pub sync_rate: ParamId,
    /// How it starts.
    pub mode: ParamId,
}

/// Translates knob positions into the settings of envelopes, LFOs and macros. `position` as
/// for [`patch`]. Shapes and assignments are left alone. Real-time safe.
pub(crate) fn set_sources(modulation: &mut Modulation, position: impl Fn(ParamId) -> f32) {
    let value = |id: ParamId| value_of(id, position(id));
    for (i, envelope) in modulation.envelopes.iter_mut().enumerate() {
        let [attack, decay, sustain, release] = ParamId::envelope(i + 1).map(value);
        *envelope = EnvelopeSettings {
            attack,
            decay,
            sustain,
            release,
        };
    }
    for (i, lfo) in modulation.lfos.iter_mut().enumerate() {
        let p = ParamId::lfo(i);
        lfo.rate = if value(p.sync) >= 0.5 {
            let rate = SYNC_RATES.get(value(p.sync_rate) as usize);
            LfoRate::Beats(rate.map_or(1.0, |r| r.1))
        } else {
            LfoRate::Hertz(value(p.rate))
        };
        lfo.mode = match value(p.mode) as usize {
            0 => LfoMode::Free,
            1 => LfoMode::Trigger,
            _ => LfoMode::Envelope,
        };
    }
    for (i, position) in modulation.macros.iter_mut().enumerate() {
        *position = value(ParamId::macro_knob(i));
    }
}

/// Real value of a parameter. A host may send nonsense; it must not reach the filters and
/// phases.
fn value_of(id: ParamId, position: f32) -> f32 {
    let spec = id.spec();
    spec.curve.value(if position.is_finite() {
        position
    } else {
        spec.default
    })
}

/// Changes the setting of one knob that can be modulated, as [`patch`] would. `target` is
/// its [`ParamId::index`]. Real-time safe.
pub(crate) fn adjust(patch: &mut Patch, target: usize, position: f32) {
    let id = ParamId(target.min(ParamId::COUNT - 1));
    let value = value_of(id, position);
    let filter = &mut patch.filter;
    let amp = &mut patch.amp_envelope;
    match id {
        ParamId::SUB_OCTAVE => patch.sub.octave = value as i32,
        ParamId::SUB_LEVEL => patch.sub.level = value,
        ParamId::NOISE_LEVEL => patch.noise.level = value,
        ParamId::AMP_ATTACK => amp.attack = value,
        ParamId::AMP_DECAY => amp.decay = value,
        ParamId::AMP_SUSTAIN => amp.sustain = value,
        ParamId::AMP_RELEASE => amp.release = value,
        ParamId::MASTER => patch.master_gain = value,
        ParamId::FILTER_CUTOFF => filter.cutoff_hz = value,
        ParamId::FILTER_RESONANCE => filter.resonance = value,
        ParamId::FILTER_DRIVE => filter.drive = value,
        ParamId::FILTER_KEY_TRACKING => filter.key_tracking = value,
        ParamId(index) if index >= AFTER_MACROS => {
            if let Some(row) = id.effect_row().filter(|r| r.can_be_modulated()) {
                (row.set)(&mut patch.effects, value);
            }
        }
        ParamId(index) => {
            let which = index / OSC_PARAMS.len();
            let Some(osc) = patch.oscillators.get_mut(which) else {
                return;
            };
            match OSC_PARAMS[index % OSC_PARAMS.len()] {
                OscParam::Position => osc.position = value,
                OscParam::WarpAmount => osc.warp_amount = value,
                OscParam::Octave => osc.octave = value as i32,
                OscParam::Semitones => osc.semitones = value as i32,
                OscParam::Fine => osc.fine_cents = value,
                OscParam::Detune => osc.detune_cents = value,
                OscParam::Blend => osc.blend = value,
                OscParam::Width => osc.width = value,
                OscParam::Pan => osc.pan = value,
                OscParam::Level => osc.level = value,
                OscParam::Enabled
                | OscParam::Table
                | OscParam::OwnTable
                | OscParam::Warp
                | OscParam::Unison => {}
            }
        }
    }
}

/// Translates knob positions into engine settings. `position` returns the knob position of
/// a parameter. Real-time safe.
pub fn patch(position: impl Fn(ParamId) -> f32) -> Patch {
    let value = |id: ParamId| value_of(id, position(id));
    let oscillator = |o: Oscillator| {
        let value = |p: OscParam| value(ParamId::osc(o, p));
        OscillatorSettings {
            enabled: value(OscParam::Enabled) >= 0.5,
            table: value(OscParam::Table) as usize,
            own_table: value(OscParam::OwnTable) >= 0.5,
            position: value(OscParam::Position),
            warp: WarpMode::from_index(value(OscParam::Warp) as usize),
            warp_amount: value(OscParam::WarpAmount),
            octave: value(OscParam::Octave) as i32,
            semitones: value(OscParam::Semitones) as i32,
            fine_cents: value(OscParam::Fine),
            unison: value(OscParam::Unison) as usize,
            detune_cents: value(OscParam::Detune),
            blend: value(OscParam::Blend),
            width: value(OscParam::Width),
            pan: value(OscParam::Pan),
            level: value(OscParam::Level),
        }
    };
    let mut effects = EffectSettings::default();
    for (i, row) in ROWS.iter().enumerate() {
        (row.set)(&mut effects, value(ParamId(AFTER_MACROS + i)));
    }
    let places = std::array::from_fn(|i| value(ParamId::effect_place(i)) as usize);
    effects.order = effect_order(&places);
    Patch {
        effects,
        oscillators: [oscillator(Oscillator::A), oscillator(Oscillator::B)],
        sub: SubSettings {
            enabled: value(ParamId::SUB_ENABLED) >= 0.5,
            shape: value(ParamId::SUB_SHAPE) as usize,
            octave: value(ParamId::SUB_OCTAVE) as i32,
            level: value(ParamId::SUB_LEVEL),
        },
        noise: NoiseSettings {
            enabled: value(ParamId::NOISE_ENABLED) >= 0.5,
            kind: value(ParamId::NOISE_KIND) as usize,
            level: value(ParamId::NOISE_LEVEL),
        },
        filter: FilterSettings {
            enabled: value(ParamId::FILTER_ENABLED) >= 0.5,
            kind: value(ParamId::FILTER_TYPE) as usize,
            cutoff_hz: value(ParamId::FILTER_CUTOFF),
            resonance: value(ParamId::FILTER_RESONANCE),
            drive: value(ParamId::FILTER_DRIVE),
            key_tracking: value(ParamId::FILTER_KEY_TRACKING),
            sources: ParamId::FILTER_SOURCES.map(|id| value(id) >= 0.5),
        },
        amp_envelope: EnvelopeSettings {
            attack: value(ParamId::AMP_ATTACK),
            decay: value(ParamId::AMP_DECAY),
            sustain: value(ParamId::AMP_SUSTAIN),
            release: value(ParamId::AMP_RELEASE),
        },
        master_gain: value(ParamId::MASTER),
        bend_range: value(ParamId::BEND_RANGE),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn the_list_is_complete_and_keys_are_unique() {
        assert_eq!(SPECS.len(), ParamId::COUNT);
        let keys: HashSet<_> = ParamId::all().map(|id| &id.spec().key).collect();
        assert_eq!(keys.len(), ParamId::COUNT);
    }

    #[test]
    fn ids_point_at_the_right_entry() {
        let key = |id: ParamId| id.spec().key.as_str();
        assert_eq!(
            key(ParamId::osc(Oscillator::A, OscParam::Enabled)),
            "osc_a_enabled"
        );
        assert_eq!(
            key(ParamId::osc(Oscillator::B, OscParam::Level)),
            "osc_b_level"
        );
        assert_eq!(key(ParamId::SUB_ENABLED), "sub_enabled");
        assert_eq!(key(ParamId::SUB_SHAPE), "sub_shape");
        assert_eq!(key(ParamId::SUB_OCTAVE), "sub_octave");
        assert_eq!(key(ParamId::SUB_LEVEL), "sub_level");
        assert_eq!(key(ParamId::NOISE_ENABLED), "noise_enabled");
        assert_eq!(key(ParamId::NOISE_KIND), "noise_kind");
        assert_eq!(key(ParamId::NOISE_LEVEL), "noise_level");
        assert_eq!(key(ParamId::AMP_ATTACK), "amp_attack");
        assert_eq!(key(ParamId::AMP_RELEASE), "amp_release");
        assert_eq!(key(ParamId::MASTER), "master");
        assert_eq!(key(ParamId::BEND_RANGE), "bend_range");
        assert_eq!(key(ParamId::FILTER_ENABLED), "filter_enabled");
        assert_eq!(key(ParamId::FILTER_KEY_TRACKING), "filter_key_tracking");
        let sources = ["filter_osc_a", "filter_osc_b", "filter_sub", "filter_noise"];
        assert_eq!(ParamId::FILTER_SOURCES.map(key), sources);
        assert_eq!(ParamId::envelope(0)[3], ParamId::AMP_RELEASE);
        assert_eq!(key(ParamId::envelope(1)[0]), "env_2_attack");
        assert_eq!(key(ParamId::envelope(2)[3]), "env_3_release");
        assert_eq!(key(ParamId::lfo(0).rate), "lfo_1_rate");
        assert_eq!(key(ParamId::lfo(3).mode), "lfo_4_mode");
        assert_eq!(key(ParamId::macro_knob(3)), "macro_4");
        assert_eq!(key(ParamId::effect(0).next().unwrap()), "fx_hyper_enabled");
        assert_eq!(key(ParamId::effect(8).next().unwrap()), "fx_eq_enabled");
        for which in 0..EFFECTS {
            let first = ParamId::effect(which).next().unwrap();
            assert!(key(first).ends_with("_enabled"));
        }
        assert_eq!(key(ParamId::effect_place(8)), "fx_order_9");
        for (i, p) in OSC_PARAMS.into_iter().enumerate() {
            assert_eq!(p as usize, i);
        }
    }

    #[test]
    fn typing_a_displayed_text_gives_the_same_display() {
        for id in ParamId::all() {
            for i in 0..=20 {
                let text = id.spec().text(i as f32 / 20.0);
                let back = id.spec().parse(&text).unwrap_or_else(|| panic!("{text}"));
                assert_eq!(id.spec().text(back), text, "{}", id.spec().key);
            }
        }
    }

    #[test]
    fn broken_host_values_fall_back_to_the_default() {
        let default = patch(|id| id.spec().default);
        assert_eq!(patch(|_| f32::NAN), default);
        let p = patch(|_| 1.0e9);
        assert_eq!(p.oscillators[0].unison, MAX_UNISON);
        assert_eq!(p.oscillators[0].table, FACTORY_NAMES.len() - 1);
    }

    #[test]
    fn modulation_changes_a_knob_as_a_hand_would() {
        let mut count = 0;
        for id in ParamId::all() {
            for position in [0.0, 0.37, 1.0] {
                let mut by_modulation = patch(|id| id.spec().default);
                adjust(&mut by_modulation, id.index(), position);
                let turned = |i: ParamId| if i == id { position } else { i.spec().default };
                if id.part().is_some() {
                    assert_eq!(by_modulation, patch(turned), "{}", id.spec().key);
                    count += 1;
                } else {
                    assert_eq!(by_modulation, patch(|id| id.spec().default));
                }
            }
        }
        assert!(count > 90);
    }

    #[test]
    fn effects_start_as_the_engine_expects_and_every_row_does_something() {
        let default = patch(|id| id.spec().default).effects;
        let engine = EffectSettings::default();
        assert_eq!(default.enabled, engine.enabled);
        assert_eq!(default.order, engine.order);
        // The last place takes whatever effect is left.
        for id in (AFTER_MACROS..AFTER_ORDER - 1).map(ParamId) {
            let far = if id.spec().default > 0.5 { 0.0 } else { 1.0 };
            let turned = |i: ParamId| if i == id { far } else { i.spec().default };
            assert_ne!(patch(turned).effects, default, "{}", id.spec().key);
        }
    }

    #[test]
    fn envelopes_lfos_and_macros_get_their_values() {
        let mut m = Modulation::default();
        set_sources(&mut m, |id| {
            if id == ParamId::lfo(1).sync {
                0.0
            } else {
                id.spec().default
            }
        });
        assert!((m.envelopes[1].decay - 0.6).abs() < 1.0e-3);
        assert_eq!(m.lfos[0].rate, LfoRate::Beats(1.0));
        assert!(matches!(m.lfos[1].rate, LfoRate::Hertz(hz) if (hz - 2.0).abs() < 1.0e-3));
        assert_eq!(m.lfos[0].mode, LfoMode::Trigger);
        set_sources(&mut m, |_| f32::NAN);
        assert_eq!(m.macros, [0.0; MACRO_COUNT]);
    }
}
