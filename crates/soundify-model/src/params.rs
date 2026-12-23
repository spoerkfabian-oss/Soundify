//! The list of all parameters: the one place that defines their ids, names, ranges and
//! defaults. App, plugin and interface all read it.

use std::sync::LazyLock;

use soundify_dsp::{
    EnvelopeSettings, FilterSettings, NoiseSettings, OscillatorSettings, Patch, SubSettings,
    WarpMode, FACTORY_NAMES, FILTER_SOURCES, FILTER_TYPES, MAX_UNISON, NOISE_KINDS,
    OSCILLATOR_COUNT, SUB_SHAPES, WARP_MODES,
};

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
    specs
});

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
    pub const COUNT: usize = AFTER_SOURCES + 16;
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

/// Translates knob positions into engine settings. `position` returns the knob position of
/// a parameter. Real-time safe.
pub fn patch(position: impl Fn(ParamId) -> f32) -> Patch {
    let value = |id: ParamId| {
        let spec = id.spec();
        let p = position(id);
        // A host may send nonsense; it must not reach the filters and phases.
        spec.curve
            .value(if p.is_finite() { p } else { spec.default })
    };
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
    Patch {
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
}
