//! The list of all parameters: the one place that defines their ids, names, ranges and
//! defaults. App, plugin and interface all read it.

use std::sync::LazyLock;

use soundify_dsp::{
    effect_order, ArpSettings, ClipSettings, EffectSettings, EnvelopeSettings, FilterSettings,
    LfoKind, LfoMode, LfoRate, Modulation, NoiseSettings, OscillatorSettings, Part, Patch,
    SampleSettings, SideChain, SplitSettings, SubSettings, VoicingSettings, WarpMode, ARP_MODES,
    ARP_STEPS, CHAINS, CLIP_COUNT, CLIP_SPEEDS, CLIP_STARTS, EFFECTS, EXTRA_ENVELOPES,
    FACTORY_NAMES, FILTER_COUNT, FILTER_SOURCES, FILTER_TYPES, LFO_COUNT, LFO_KINDS, LOOP_MODES,
    MACRO_COUNT, MAX_UNISON, NOISE_KINDS, OSCILLATOR_COUNT, OSCILLATOR_KINDS, OUTPUTS, SIDE_CHAINS,
    SPLIT_MODES, SUB_SHAPES, WARP_MODES,
};

use crate::choices::{
    Choice, FIRST_FILTERS, FIRST_TABLES, FIRST_WARPS, MORE_FILTERS, MORE_TABLES, MORE_WARPS,
};
use crate::effect_params::{
    end_specs, output_spec, slot_spec, split_specs, Row, Shown, LATER_ROWS, ROWS,
};
use crate::value::{Curve, Format};

/// A parameter, as its place in the list of all parameters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ParamId(usize);

/// The wavetable oscillators.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[allow(missing_docs)]
pub enum Oscillator {
    A,
    B,
    C,
}

impl Oscillator {
    /// All of them.
    pub const ALL: [Self; OSCILLATOR_COUNT] = [Self::A, Self::B, Self::C];

    /// Its letter.
    pub fn letter(self) -> &'static str {
        ["A", "B", "C"][self as usize]
    }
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
    /// Wavetables that came later, see [`crate::Choice`].
    MoreTables,
    /// Warps that came later.
    MoreWarps,
    Warp2,
    Warp2Amount,
    /// Wavetable, recording or grains.
    Kind,
    /// Key at which the recording sounds as it is.
    Root,
    Start,
    End,
    LoopMode,
    LoopStart,
    GrainSize,
    GrainRate,
    Spray,
    Scan,
    Scatter,
    Stretch,
    Shift,
    Clean,
    Smear,
    /// Transposition that glides.
    Pitch,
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

/// These came later and stand at the end.
const LATER_OSC_PARAMS: [OscParam; 4] = [
    OscParam::MoreTables,
    OscParam::MoreWarps,
    OscParam::Warp2,
    OscParam::Warp2Amount,
];

/// Playing recordings came last.
const SAMPLE_PARAMS: [OscParam; 11] = [
    OscParam::Kind,
    OscParam::Root,
    OscParam::Start,
    OscParam::End,
    OscParam::LoopMode,
    OscParam::LoopStart,
    OscParam::GrainSize,
    OscParam::GrainRate,
    OscParam::Spray,
    OscParam::Scan,
    OscParam::Scatter,
];

/// Taking recordings apart into tones came after that.
const SPECTRAL_PARAMS: [OscParam; 4] = [
    OscParam::Stretch,
    OscParam::Shift,
    OscParam::Clean,
    OscParam::Smear,
];

/// And after that this one.
const GLIDING_PARAMS: [OscParam; 1] = [OscParam::Pitch];

/// Oscillators A and B. C came later and stands further down.
const AFTER_OSCILLATORS: usize = 2 * OSC_PARAMS.len();

static ROWS_TABLE: [Row; ROWS.len()] = ROWS;
static LATER_TABLE: [Row; LATER_ROWS.len()] = LATER_ROWS;

/// First parameter of FX 1 or FX 2; the main chain is spread over the list.
fn side_start(chain: usize) -> Option<usize> {
    let side = chain.checked_sub(1)?.min(SIDE_CHAINS - 1);
    Some(AFTER_LATER_ORDER + side * CHAIN_LEN)
}

/// The sub oscillator has 4 parameters, the noise source 3.
const AFTER_SOURCES: usize = AFTER_OSCILLATORS + 7;
/// Volume envelope, master, bend range and filter.
const AFTER_FILTER: usize = AFTER_SOURCES + 16;
/// Eight settings, then loudness and semitones of every step.
const AFTER_ARP: usize = AFTER_FILTER_2 + ARP_KNOBS + 2 * ARP_STEPS;
/// Later parameters of all oscillators, and of both filters.
const AFTER_LATER_OSC: usize = AFTER_ARP + OSCILLATOR_COUNT * LATER_OSC_PARAMS.len();
const AFTER_MORE_FILTERS: usize = AFTER_LATER_OSC + FILTER_COUNT;
const AFTER_SAMPLES: usize = AFTER_MORE_FILTERS + OSCILLATOR_COUNT * SAMPLE_PARAMS.len();
const ARP_KNOBS: usize = 8;
const FILTER_1: usize = AFTER_SOURCES + 6;
const FILTER_2: usize = AFTER_OSC_C + 1;
/// The first envelopes (besides the one for the volume), LFOs and macros. More came later and
/// stand at the end.
const FIRST_ENVELOPES: usize = 2;
const FIRST_LFOS: usize = 4;
const FIRST_MACROS: usize = 4;
const AFTER_ENVELOPES: usize = AFTER_FILTER + 4 * FIRST_ENVELOPES;
const AFTER_LFOS: usize = AFTER_ENVELOPES + 4 * FIRST_LFOS;
const AFTER_MACROS: usize = AFTER_LFOS + FIRST_MACROS;
const AFTER_MORE_ENVELOPES: usize = AFTER_SAMPLES + 4 * (EXTRA_ENVELOPES - FIRST_ENVELOPES);
const AFTER_MORE_LFOS: usize = AFTER_MORE_ENVELOPES + 4 * (LFO_COUNT - FIRST_LFOS);
const AFTER_MORE_MACROS: usize = AFTER_MORE_LFOS + MACRO_COUNT - FIRST_MACROS;
/// Later settings of all envelopes, then of all LFOs.
const AFTER_ENVELOPE_EXTRAS: usize = AFTER_MORE_MACROS + 3 * (1 + EXTRA_ENVELOPES);
const AFTER_LFO_EXTRAS: usize = AFTER_ENVELOPE_EXTRAS + 4 * LFO_COUNT;
const AFTER_EFFECTS: usize = AFTER_MACROS + ROWS.len();
const AFTER_ORDER: usize = AFTER_EFFECTS + FIRST_EFFECTS;
/// The effects of the first release; later ones have their parameters at the end.
const FIRST_EFFECTS: usize = 9;
const AFTER_LATER_EFFECTS: usize = AFTER_LFO_EXTRAS + LATER_ROWS.len();
const AFTER_LATER_ORDER: usize = AFTER_LATER_EFFECTS + EFFECTS - FIRST_EFFECTS;
/// FX 1 and FX 2: all settings of all effects, their order, then level and way of the chain.
const CHAIN_ROWS: usize = ROWS.len() + LATER_ROWS.len();
const CHAIN_LEN: usize = CHAIN_ROWS + EFFECTS + 2;
const AFTER_CHAINS: usize = AFTER_LATER_ORDER + SIDE_CHAINS * CHAIN_LEN;
const AFTER_SPLIT: usize = AFTER_CHAINS + 3;
const AFTER_OUTPUTS: usize = AFTER_SPLIT + OUTPUTS;
/// Parameters of the sequencer.
const CLIP_PARAMS: usize = 8;
const AFTER_CLIPS: usize = AFTER_OUTPUTS + CLIP_PARAMS;
const AFTER_SPECTRAL: usize = AFTER_CLIPS + OSCILLATOR_COUNT * SPECTRAL_PARAMS.len();
const AFTER_PITCH: usize = AFTER_SPECTRAL + OSCILLATOR_COUNT * GLIDING_PARAMS.len();
/// How notes follow each other.
const VOICE_PARAMS: usize = 4;
const AFTER_VOICE: usize = AFTER_PITCH + VOICE_PARAMS;
const AFTER_OSC_C: usize = AFTER_ORDER + OSC_PARAMS.len();
/// The button that sends oscillator C through the first filter, the second filter and the
/// button that puts the filters in series.
const AFTER_FILTER_2: usize = AFTER_OSC_C + 1 + FILTER_PARAMS + 1;
/// Parameters of a filter. The first one has the last of them further down.
const FILTER_PARAMS: usize = 6 + FILTER_SOURCES;
/// Place of the later one that can be modulated, behind those.
const FILTER_MORPH: usize = FILTER_PARAMS;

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

    /// Text for a knob position, with more digits.
    pub fn exact_text(&self, position: f32) -> String {
        self.format.exact(self.curve.value(position))
    }

    /// The nearest position the parameter can have.
    pub fn nearest(&self, position: f32) -> f32 {
        match self.curve.step_count() {
            Some(_) => self.curve.position(self.curve.value(position)),
            None => position,
        }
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
    let switch = steps(0, 1);
    let [mut filter_1, filter_2] = [("filter", "Filter"), ("filter_2", "Filter 2")]
        .map(|(key, name)| filter_specs(key, name).to_vec());
    // This source came later.
    let from_c = filter_1.pop();
    specs.append(&mut filter_1);
    for number in 2..2 + FIRST_ENVELOPES {
        specs.extend(envelope_specs(number));
    }
    for number in 1..=FIRST_LFOS {
        specs.extend(lfo_specs(number));
    }
    specs.extend((1..=FIRST_MACROS).map(macro_spec));
    specs.extend(ROWS.iter().map(|row| row.spec(0)));
    specs.extend((0..FIRST_EFFECTS).map(|place| slot_spec(0, place)));
    specs.extend(OSC_PARAMS.map(|p| oscillator_spec(Oscillator::C, p)));
    specs.extend(from_c);
    specs.extend(filter_2);
    specs.push(spec(
        "filter_2_series".into(),
        "Filters In Series".into(),
        "SERIES",
        "Filter 2",
        switch,
        Format::Switch,
        0.0,
    ));
    specs.extend(arp_specs());
    for oscillator in Oscillator::ALL {
        specs.extend(LATER_OSC_PARAMS.map(|p| oscillator_spec(oscillator, p)));
    }
    for (key, group) in [("filter", "Filter"), ("filter_2", "Filter 2")] {
        specs.push(spec(
            format!("{key}_more_types"),
            format!("{group} More Types"),
            "TYPE",
            group,
            steps(0, LAST_KEPT),
            Format::Choice(&MORE_FILTERS),
            0.0,
        ));
    }
    for oscillator in Oscillator::ALL {
        specs.extend(SAMPLE_PARAMS.map(|p| oscillator_spec(oscillator, p)));
    }
    for number in 2 + FIRST_ENVELOPES..2 + EXTRA_ENVELOPES {
        specs.extend(envelope_specs(number));
    }
    for number in FIRST_LFOS + 1..=LFO_COUNT {
        specs.extend(lfo_specs(number));
    }
    specs.extend((FIRST_MACROS + 1..=MACRO_COUNT).map(macro_spec));
    for number in 1..=1 + EXTRA_ENVELOPES {
        specs.extend(more_envelope_specs(number));
    }
    for number in 1..=LFO_COUNT {
        specs.extend(more_lfo_specs(number));
    }
    specs.extend(LATER_ROWS.iter().map(|row| row.spec(0)));
    specs.extend((FIRST_EFFECTS..EFFECTS).map(|place| slot_spec(0, place)));
    for chain in 1..CHAINS {
        specs.extend(ROWS.iter().chain(&LATER_ROWS).map(|row| row.spec(chain)));
        specs.extend((0..EFFECTS).map(|place| slot_spec(chain, place)));
        specs.extend(end_specs(chain));
    }
    specs.extend(split_specs());
    specs.extend((0..OUTPUTS).map(output_spec));
    specs.extend(clip_specs());
    for oscillator in Oscillator::ALL {
        specs.extend(SPECTRAL_PARAMS.map(|p| oscillator_spec(oscillator, p)));
    }
    for oscillator in Oscillator::ALL {
        specs.extend(GLIDING_PARAMS.map(|p| oscillator_spec(oscillator, p)));
    }
    specs.extend(voice_specs());
    for (key, group) in [("filter", "Filter"), ("filter_2", "Filter 2")] {
        specs.push(spec(
            format!("{key}_morph"),
            format!("{group} Morph"),
            "MORPH",
            group,
            AMOUNT,
            Format::Percent,
            0.0,
        ));
    }
    specs
});

/// Groups; the first envelope shapes the volume.
const ENVELOPES: [&str; 1 + EXTRA_ENVELOPES] = ["Amp Envelope", "Env 2", "Env 3", "Env 4"];
const LFOS: [&str; LFO_COUNT] = [
    "LFO 1", "LFO 2", "LFO 3", "LFO 4", "LFO 5", "LFO 6", "LFO 7", "LFO 8", "LFO 9", "LFO 10",
];
const MACROS: [&str; MACRO_COUNT] = [
    "MACRO 1", "MACRO 2", "MACRO 3", "MACRO 4", "MACRO 5", "MACRO 6", "MACRO 7", "MACRO 8",
];

/// "ATTACK" as "Attack".
fn word(label: &str) -> String {
    let (first, rest) = label.split_at(1);
    format!("{first}{}", rest.to_lowercase())
}

/// Times: fine control over short ones.
const fn seconds(max: f32) -> Curve {
    Curve::Power { max, exponent: 3.0 }
}

const AMOUNT: Curve = Curve::Linear { min: 0.0, max: 1.0 };

/// Attack, decay, sustain and release of an envelope, counted from 1 as its name.
fn envelope_specs(number: usize) -> [ParamSpec; 4] {
    let group = ENVELOPES[number - 1];
    [
        ("attack", "ATTACK", seconds(10.0), Format::Seconds, 0.003),
        ("decay", "DECAY", seconds(10.0), Format::Seconds, 0.6),
        ("sustain", "SUSTAIN", AMOUNT, Format::Percent, 0.0),
        ("release", "RELEASE", seconds(10.0), Format::Seconds, 0.25),
    ]
    .map(|(key, label, curve, format, default)| {
        spec(
            format!("env_{number}_{key}"),
            format!("{group} {}", word(label)),
            label,
            group,
            curve,
            format,
            default,
        )
    })
}

/// What all envelopes got later.
fn more_envelope_specs(number: usize) -> [ParamSpec; 3] {
    let group = ENVELOPES[number - 1];
    let (key_prefix, name_prefix) = match number {
        1 => ("amp".to_owned(), "Amp"),
        n => (format!("env_{n}"), group),
    };
    let bend = Curve::Linear {
        min: -1.0,
        max: 1.0,
    };
    [
        ("delay", "DELAY", seconds(10.0), Format::Seconds),
        ("hold", "HOLD", seconds(10.0), Format::Seconds),
        ("curve", "CURVE", bend, Format::Percent),
    ]
    .map(|(key, label, curve, format)| {
        spec(
            format!("{key_prefix}_{key}"),
            format!("{name_prefix} {}", word(label)),
            label,
            group,
            curve,
            format,
            0.0,
        )
    })
}

/// Speed and start of an LFO.
fn lfo_specs(number: usize) -> [ParamSpec; 4] {
    let group = LFOS[number - 1];
    let rate = Curve::Exponential {
        min: 0.02,
        max: 40.0,
    };
    let steps = |max| Curve::Steps { min: 0, max };
    let (sync_rate, mode) = (steps(last(&SYNC_NAMES)), steps(last(&LFO_MODES)));
    let (rates, modes) = (Format::Choice(&SYNC_NAMES), Format::Choice(&LFO_MODES));
    [
        ("rate", "Rate", "RATE", rate, Format::Hertz, 2.0),
        ("sync", "Tempo Sync", "SYNC", steps(1), Format::Switch, 1.0),
        ("sync_rate", "Synced Rate", "RATE", sync_rate, rates, 8.0),
        ("mode", "Mode", "MODE", mode, modes, 1.0),
    ]
    .map(|(key, name, label, curve, format, default)| {
        spec(
            format!("lfo_{number}_{key}"),
            format!("{group} {name}"),
            label,
            group,
            curve,
            format,
            default,
        )
    })
}

/// What all LFOs got later.
fn more_lfo_specs(number: usize) -> [ParamSpec; 4] {
    let group = LFOS[number - 1];
    let kind = Curve::Steps {
        min: 0,
        max: LAST_KEPT,
    };
    [
        ("kind", "KIND", kind, Format::Choice(&LFO_KINDS)),
        ("delay", "DELAY", seconds(10.0), Format::Seconds),
        ("rise", "RISE", seconds(10.0), Format::Seconds),
        ("smooth", "SMOOTH", AMOUNT, Format::Percent),
    ]
    .map(|(key, label, curve, format)| {
        spec(
            format!("lfo_{number}_{key}"),
            format!("{group} {}", word(label)),
            label,
            group,
            curve,
            format,
            0.0,
        )
    })
}

fn macro_spec(number: usize) -> ParamSpec {
    spec(
        format!("macro_{number}"),
        format!("Macro {number}"),
        MACROS[number - 1],
        "Macros",
        AMOUNT,
        Format::Percent,
        0.0,
    )
}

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

fn filter_specs(key_prefix: &str, group: &'static str) -> [ParamSpec; FILTER_PARAMS] {
    let cutoff = Curve::Exponential {
        min: 20.0,
        max: 20_000.0,
    };
    let steps = |max| Curve::Steps { min: 0, max };
    let types = steps(FIRST_FILTERS as i32 - 1);
    let (amount, switch) = (Curve::Linear { min: 0.0, max: 1.0 }, steps(1));
    let (type_names, percent) = (
        Format::Choice(FILTER_TYPES.split_at(FIRST_FILTERS).0),
        Format::Percent,
    );
    [
        ("enabled", "On", "ON", switch, Format::Switch, 0.0),
        ("type", "Type", "TYPE", types, type_names, 1.0),
        ("cutoff", "Cutoff", "CUTOFF", cutoff, Format::Hertz, 1_000.0),
        ("resonance", "Resonance", "RES", amount, percent, 0.0),
        ("drive", "Drive", "DRIVE", amount, percent, 0.0),
        ("key_tracking", "Key Tracking", "KEYS", amount, percent, 0.0),
        ("osc_a", "Osc A", "A", switch, Format::Switch, 1.0),
        ("osc_b", "Osc B", "B", switch, Format::Switch, 1.0),
        ("sub", "Sub", "SUB", switch, Format::Switch, 1.0),
        ("noise", "Noise", "NOISE", switch, Format::Switch, 1.0),
        ("osc_c", "Osc C", "C", switch, Format::Switch, 1.0),
    ]
    .map(|(key, name, label, curve, format, default)| {
        let key = format!("{key_prefix}_{key}");
        let name = format!("{group} {name}");
        spec(key, name, label, group, curve, format, default)
    })
}

/// Number of the last of these names.
fn last(names: &[&str]) -> i32 {
    names.len() as i32 - 1
}

fn arp_specs() -> impl Iterator<Item = ParamSpec> {
    let steps = |min, max| Curve::Steps { min, max };
    let amount = |min| Curve::Linear { min, max: 1.0 };
    let (switch, percent) = (steps(0, 1), Format::Percent);
    let modes = steps(0, last(&ARP_MODES));
    let rates = steps(0, last(&SYNC_NAMES));
    let (mode_names, rate_names) = (Format::Choice(&ARP_MODES), Format::Choice(&SYNC_NAMES));
    let pattern = steps(1, ARP_STEPS as i32);
    let knobs: [(_, _, _, _, _, f32); ARP_KNOBS] = [
        ("enabled", "On", "ON", switch, Format::Switch, 0.0),
        ("mode", "Mode", "MODE", modes, mode_names, 0.0),
        ("rate", "Rate", "RATE", rates, rate_names, 14.0),
        (
            "octaves",
            "Octaves",
            "OCTAVES",
            steps(1, 4),
            Format::Count,
            1.0,
        ),
        ("gate", "Gate", "GATE", amount(0.05), percent, 0.5),
        ("swing", "Swing", "SWING", amount(0.0), percent, 0.0),
        ("hold", "Hold", "HOLD", switch, Format::Switch, 0.0),
        ("steps", "Steps", "STEPS", pattern, Format::Count, 16.0),
    ];
    let group = "Arpeggiator";
    let arp = move |key: String, name: String, label, curve, format, default| {
        let (key, name) = (format!("arp_{key}"), format!("Arp {name}"));
        spec(key, name, label, group, curve, format, default)
    };
    let knobs = knobs.map(|(key, name, label, curve, format, default)| {
        arp(key.into(), name.into(), label, curve, format, default)
    });
    let levels = (1..=ARP_STEPS).map(move |i| {
        let (key, name) = (format!("level_{i}"), format!("Level {i}"));
        arp(key, name, "LEVEL", amount(0.0), percent, 1.0)
    });
    let transposition = (1..=ARP_STEPS).map(move |i| {
        let (key, name) = (format!("semitones_{i}"), format!("Semitones {i}"));
        arp(key, name, "", steps(-24, 24), Format::Semitones, 0.0)
    });
    knobs.into_iter().chain(levels).chain(transposition)
}

fn voice_specs() -> [ParamSpec; VOICE_PARAMS] {
    let switch = Curve::Steps { min: 0, max: 1 };
    // Half of the way is an eighth of a second.
    let time = Curve::Power {
        max: 2.0,
        exponent: 4.0,
    };
    [
        ("mono", "Mono", "MONO", switch, Format::Switch),
        ("legato", "Legato", "LEGATO", switch, Format::Switch),
        ("glide", "Glide", "GLIDE", time, Format::Seconds),
        (
            "glide_always",
            "Glide Always",
            "ALWAYS",
            switch,
            Format::Switch,
        ),
    ]
    .map(|(key, name, label, curve, format)| {
        let key = format!("voice_{key}");
        spec(key, name.into(), label, "Voice", curve, format, 0.0)
    })
}

fn clip_specs() -> [ParamSpec; CLIP_PARAMS] {
    let steps = |min, max| Curve::Steps { min, max };
    let (switch, on_off) = (steps(0, 1), Format::Switch);
    let speeds = steps(0, last(&CLIP_SPEEDS));
    let semitones = steps(-24, 24);
    [
        ("enabled", "On", "ON", switch, on_off, 0.0),
        (
            "pattern",
            "Pattern",
            "PATTERN",
            steps(1, CLIP_COUNT as i32),
            Format::Count,
            1.0,
        ),
        (
            "start",
            "Start",
            "START",
            steps(0, last(&CLIP_STARTS)),
            Format::Choice(&CLIP_STARTS),
            0.0,
        ),
        (
            "speed",
            "Speed",
            "SPEED",
            speeds,
            Format::Choice(&CLIP_SPEEDS),
            2.0,
        ),
        (
            "transpose",
            "Transpose",
            "TRANSPOSE",
            semitones,
            Format::Semitones,
            0.0,
        ),
        ("swing", "Swing", "SWING", AMOUNT, Format::Percent, 0.0),
        ("loop", "Loop", "LOOP", switch, on_off, 1.0),
        ("hold", "Hold", "HOLD", switch, on_off, 0.0),
    ]
    .map(|(key, name, label, curve, format, default)| {
        let (key, name) = (format!("seq_{key}"), format!("Seq {name}"));
        spec(key, name, label, "Sequencer", curve, format, default)
    })
}

fn oscillator_spec(oscillator: Oscillator, param: OscParam) -> ParamSpec {
    let steps = |min, max| Curve::Steps { min, max };
    let linear = |min, max| Curve::Linear { min, max };
    let is_a = oscillator == Oscillator::A;
    let unison = MAX_UNISON as i32;
    let (amount, percent) = (linear(0.0, 1.0), Format::Percent);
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
                steps(0, FIRST_TABLES as i32 - 1),
                Format::Choice(FACTORY_NAMES.split_at(FIRST_TABLES).0),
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
            steps(0, FIRST_WARPS as i32 - 1),
            Format::Choice(WARP_MODES.split_at(FIRST_WARPS).0),
            0.0,
        ),
        OscParam::WarpAmount => (
            "warp_amount",
            "Warp Amount",
            "WARP 1",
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
        OscParam::MoreTables => (
            "more_tables",
            "More Wavetables",
            "TABLE",
            steps(0, 255),
            Format::Choice(&MORE_TABLES),
            0.0,
        ),
        OscParam::MoreWarps => (
            "more_warps",
            "More Warp Modes",
            "WARP",
            steps(0, LAST_KEPT),
            Format::Choice(&MORE_WARPS),
            0.0,
        ),
        OscParam::Warp2 => (
            "warp_2",
            "Warp 2 Mode",
            "WARP 2",
            steps(0, LAST_KEPT),
            Format::Choice(&WARP_MODES),
            0.0,
        ),
        OscParam::Warp2Amount => (
            "warp_2_amount",
            "Warp 2 Amount",
            "WARP 2",
            linear(0.0, 1.0),
            Format::Percent,
            0.0,
        ),
        OscParam::Kind => {
            let names = Format::Choice(&OSCILLATOR_KINDS);
            ("kind", "Kind", "KIND", steps(0, 15), names, 0.0)
        }
        OscParam::Root => ("root", "Root Key", "ROOT", steps(0, 127), Format::Key, 60.0),
        OscParam::Start => ("start", "Start", "START", amount, percent, 0.0),
        OscParam::End => ("end", "End", "END", amount, percent, 1.0),
        OscParam::LoopMode => {
            let names = Format::Choice(&LOOP_MODES);
            ("loop_mode", "Loop Mode", "LOOP", steps(0, 15), names, 0.0)
        }
        OscParam::LoopStart => ("loop_start", "Loop Start", "LOOP", amount, percent, 0.0),
        OscParam::GrainSize => {
            let (min, max) = (0.005, 1.0);
            let curve = Curve::Exponential { min, max };
            (
                "grain_size",
                "Grain Size",
                "SIZE",
                curve,
                Format::Seconds,
                0.08,
            )
        }
        OscParam::GrainRate => {
            let (min, max) = (1.0, 200.0);
            let curve = Curve::Exponential { min, max };
            (
                "grain_rate",
                "Grain Rate",
                "RATE",
                curve,
                Format::Hertz,
                25.0,
            )
        }
        OscParam::Spray => {
            let curve = Curve::Power {
                max: 1.0,
                exponent: 2.0,
            };
            ("spray", "Spray", "SPRAY", curve, percent, 0.02)
        }
        OscParam::Scan => ("scan", "Scan", "SCAN", linear(-2.0, 2.0), percent, 0.0),
        OscParam::Scatter => {
            let curve = Curve::Power {
                max: 2_400.0,
                exponent: 3.0,
            };
            (
                "scatter",
                "Pitch Scatter",
                "SCATTER",
                curve,
                Format::Cents,
                0.0,
            )
        }
        OscParam::Stretch => (
            "stretch",
            "Stretch",
            "STRETCH",
            linear(-1.0, 1.0),
            percent,
            0.0,
        ),
        OscParam::Shift => ("shift", "Shift", "SHIFT", linear(-4.0, 4.0), percent, 0.0),
        OscParam::Clean => ("clean", "Clean", "CLEAN", amount, percent, 0.0),
        OscParam::Smear => ("smear", "Smear", "SMEAR", amount, percent, 0.0),
        OscParam::Pitch => (
            "pitch",
            "Pitch",
            "PITCH",
            linear(-48.0, 48.0),
            Format::Pitch,
            0.0,
        ),
        OscParam::Level => ("level", "Level", "LEVEL", LEVEL, Format::Decibels, 0.75),
    };
    let (key_prefix, name_prefix, group) = match oscillator {
        Oscillator::A => ("osc_a", "A", "Oscillator A"),
        Oscillator::B => ("osc_b", "B", "Oscillator B"),
        Oscillator::C => ("osc_c", "C", "Oscillator C"),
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
    pub const COUNT: usize = AFTER_VOICE + FILTER_COUNT;
    /// One note at a time.
    pub const MONO: Self = Self(AFTER_PITCH);
    /// Keys pressed while another is held only change the pitch.
    pub const LEGATO: Self = Self(AFTER_PITCH + 1);
    /// Time from one pitch to the next.
    pub const GLIDE: Self = Self(AFTER_PITCH + 2);
    /// Glide even if the last key is up.
    pub const GLIDE_ALWAYS: Self = Self(AFTER_PITCH + 3);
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
    /// First filter on or off.
    pub const FILTER_ENABLED: Self = Self(FILTER_1);
    /// Cutoff frequency of the first filter.
    pub const FILTER_CUTOFF: Self = Self(FILTER_1 + 2);
    /// Peak at the cutoff frequency of the first filter.
    pub const FILTER_RESONANCE: Self = Self(FILTER_1 + 3);
    /// Everything that leaves the first filter goes through the second one.
    pub const FILTER_SERIES: Self = Self(AFTER_FILTER_2 - 1);

    /// The parameters of the arpeggiator.
    pub fn arpeggiator() -> ArpParams {
        let id = |i| Self(AFTER_FILTER_2 + i);
        ArpParams {
            enabled: id(0),
            mode: id(1),
            rate: id(2),
            octaves: id(3),
            gate: id(4),
            swing: id(5),
            hold: id(6),
            steps: id(7),
            levels: std::array::from_fn(|i| id(ARP_KNOBS + i)),
            transpose: std::array::from_fn(|i| id(ARP_KNOBS + ARP_STEPS + i)),
        }
    }

    /// The parameters of the sequencer.
    pub fn sequencer() -> ClipParams {
        let id = |i| Self(AFTER_OUTPUTS + i);
        ClipParams {
            enabled: id(0),
            pattern: id(1),
            start: id(2),
            speed: id(3),
            transpose: id(4),
            swing: id(5),
            looping: id(6),
            hold: id(7),
        }
    }

    /// The parameters of a filter.
    pub fn filter(which: usize) -> FilterParams {
        let first = if which == 0 { FILTER_1 } else { FILTER_2 };
        let mut sources = std::array::from_fn(|i| Self(first + 6 + i));
        if which == 0 {
            sources[FILTER_SOURCES - 1] = Self(AFTER_OSC_C);
        }
        let more_types = Self(AFTER_LATER_OSC + which.min(FILTER_COUNT - 1));
        FilterParams {
            enabled: Self(first),
            kind: Self(first + 1),
            more_types,
            cutoff: Self(first + 2),
            resonance: Self(first + 3),
            drive: Self(first + 4),
            key_tracking: Self(first + 5),
            morph: Self(AFTER_VOICE + which.min(FILTER_COUNT - 1)),
            sources,
        }
    }

    /// The filter it belongs to and its place there, except for the sources.
    fn filter_place(self) -> Option<(usize, usize)> {
        if let Some(which) = self.0.checked_sub(AFTER_VOICE) {
            return (which < FILTER_COUNT).then_some((which, FILTER_MORPH));
        }
        [FILTER_1, FILTER_2]
            .iter()
            .enumerate()
            .find_map(|(which, first)| {
                let place = self.0.checked_sub(*first)?;
                (place < 6).then_some((which, place))
            })
    }

    /// The oscillator it belongs to.
    fn osc_param(self) -> Option<(usize, OscParam)> {
        if let Some(place) = self.0.checked_sub(AFTER_ARP) {
            let which = place / LATER_OSC_PARAMS.len();
            let param = LATER_OSC_PARAMS[place % LATER_OSC_PARAMS.len()];
            if which < OSCILLATOR_COUNT {
                return Some((which, param));
            }
            let place = self.0.checked_sub(AFTER_MORE_FILTERS)?;
            let which = place / SAMPLE_PARAMS.len();
            let param = SAMPLE_PARAMS[place % SAMPLE_PARAMS.len()];
            if which < OSCILLATOR_COUNT {
                return Some((which, param));
            }
            let place = self.0.checked_sub(AFTER_CLIPS)?;
            let which = place / SPECTRAL_PARAMS.len();
            let param = SPECTRAL_PARAMS[place % SPECTRAL_PARAMS.len()];
            if which < OSCILLATOR_COUNT {
                return Some((which, param));
            }
            let place = self.0.checked_sub(AFTER_SPECTRAL)?;
            let which = place / GLIDING_PARAMS.len();
            let param = GLIDING_PARAMS[place % GLIDING_PARAMS.len()];
            return (which < OSCILLATOR_COUNT).then_some((which, param));
        }
        let place = match self.0 {
            i if i < AFTER_OSCILLATORS => i,
            i => i.checked_sub(AFTER_ORDER)? + AFTER_OSCILLATORS,
        };
        let which = place / OSC_PARAMS.len();
        (which < OSCILLATOR_COUNT).then(|| (which, OSC_PARAMS[place % OSC_PARAMS.len()]))
    }

    /// A parameter of an oscillator.
    pub const fn osc(oscillator: Oscillator, param: OscParam) -> Self {
        let (place, count) = (param as usize, OSC_PARAMS.len());
        let later = count + LATER_OSC_PARAMS.len();
        let last = later + SAMPLE_PARAMS.len();
        let gliding = last + SPECTRAL_PARAMS.len();
        if place >= gliding {
            let first = AFTER_SPECTRAL + oscillator as usize * GLIDING_PARAMS.len();
            return Self(first + place - gliding);
        }
        if place >= last {
            let first = AFTER_CLIPS + oscillator as usize * SPECTRAL_PARAMS.len();
            return Self(first + place - last);
        }
        if place >= later {
            let first = AFTER_MORE_FILTERS + oscillator as usize * SAMPLE_PARAMS.len();
            return Self(first + place - later);
        }
        if place >= count {
            let first = AFTER_ARP + oscillator as usize * LATER_OSC_PARAMS.len();
            return Self(first + place - count);
        }
        let first = match oscillator {
            Oscillator::A => 0,
            Oscillator::B => OSC_PARAMS.len(),
            Oscillator::C => AFTER_ORDER,
        };
        Self(first + param as usize)
    }

    /// Attack, decay, sustain and release of an envelope. The first one shapes the volume.
    pub fn envelope(number: usize) -> [Self; 4] {
        let first = match number {
            0 => AFTER_SOURCES,
            n if n <= FIRST_ENVELOPES => AFTER_FILTER + 4 * (n - 1),
            n => AFTER_SAMPLES + 4 * (n.min(EXTRA_ENVELOPES) - 1 - FIRST_ENVELOPES),
        };
        [0, 1, 2, 3].map(|i| Self(first + i))
    }

    /// Delay, hold and curve of the attack of an envelope.
    pub fn envelope_extras(number: usize) -> [Self; 3] {
        let first = AFTER_MORE_MACROS + 3 * number.min(EXTRA_ENVELOPES);
        [0, 1, 2].map(|i| Self(first + i))
    }

    /// The parameters of an LFO.
    pub fn lfo(number: usize) -> LfoParams {
        let number = number.min(LFO_COUNT - 1);
        let first = match number.checked_sub(FIRST_LFOS) {
            None => AFTER_ENVELOPES + 4 * number,
            Some(later) => AFTER_MORE_ENVELOPES + 4 * later,
        };
        let more = AFTER_ENVELOPE_EXTRAS + 4 * number;
        LfoParams {
            rate: Self(first),
            sync: Self(first + 1),
            sync_rate: Self(first + 2),
            mode: Self(first + 3),
            kind: Self(more),
            delay: Self(more + 1),
            rise: Self(more + 2),
            smooth: Self(more + 3),
        }
    }

    /// A macro knob.
    pub fn macro_knob(number: usize) -> Self {
        let number = number.min(MACRO_COUNT - 1);
        Self(match number.checked_sub(FIRST_MACROS) {
            None => AFTER_LFOS + number,
            Some(later) => AFTER_MORE_LFOS + later,
        })
    }

    /// The parameters of an effect in a chain (by its place in
    /// [`CHAIN_NAMES`](soundify_dsp::CHAIN_NAMES)), by its place in
    /// [`EFFECT_NAMES`](soundify_dsp::EFFECT_NAMES). The first one switches it on.
    pub fn effect(chain: usize, which: usize) -> impl Iterator<Item = Self> {
        let own = move |(_, row): &(Self, &Row)| row.effect == which;
        Self::effect_rows(chain).filter(own).map(|(id, _)| id)
    }

    /// A place in the order of the effects of a chain. It holds the number of an effect.
    pub fn effect_place(chain: usize, place: usize) -> Self {
        let place = place.min(EFFECTS - 1);
        Self(if let Some(start) = side_start(chain) {
            start + CHAIN_ROWS + place
        } else if let Some(later) = place.checked_sub(FIRST_EFFECTS) {
            AFTER_LATER_EFFECTS + later
        } else {
            AFTER_EFFECTS + place
        })
    }

    /// Level of FX 1 or FX 2, and the switch that sends it through the main chain. The main
    /// chain has none.
    pub fn chain_end(chain: usize) -> Option<[Self; 2]> {
        let end = side_start(chain)? + CHAIN_ROWS + EFFECTS;
        Some([Self(end), Self(end + 1)])
    }

    /// How the main sound is shared between the chains.
    pub const SPLIT_MODE: Self = Self(AFTER_CHAINS);
    /// Where the bands of the splitter meet.
    pub const SPLIT_HERTZ: [Self; 2] = [Self(AFTER_CHAINS + 1), Self(AFTER_CHAINS + 2)];

    /// The chain that a source or a filter goes to; `place` as in
    /// [`Patch::outputs`](soundify_dsp::Patch::outputs).
    pub fn output(place: usize) -> Self {
        Self(AFTER_SPLIT + place.min(OUTPUTS - 1))
    }

    /// All settings of all effects of a chain.
    fn effect_rows(chain: usize) -> impl Iterator<Item = (Self, &'static Row)> {
        let side = side_start(chain);
        let first = side.unwrap_or(AFTER_MACROS);
        let later = side.map_or(AFTER_LFO_EXTRAS, |start| start + ROWS.len());
        let ids = (first..).map(Self).zip(&ROWS_TABLE);
        ids.chain((later..).map(Self).zip(&LATER_TABLE))
    }

    /// Whether a parameter of an effect does something at the moment. `effects` are the
    /// current settings.
    pub fn is_shown(self, effects: &EffectSettings) -> bool {
        let Some((_, row)) = self.effect_row() else {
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

    /// The chain and the effect setting that it is, if it is one.
    fn effect_row(self) -> Option<(usize, &'static Row)> {
        let find = |first: usize, later: usize| {
            let row = self.0.checked_sub(first).and_then(|i| ROWS_TABLE.get(i));
            row.or_else(|| LATER_TABLE.get(self.0.checked_sub(later)?))
        };
        match self.0.checked_sub(AFTER_LATER_ORDER) {
            None => Some((0, find(AFTER_MACROS, AFTER_LFO_EXTRAS)?)),
            Some(place) if self.0 < AFTER_CHAINS => {
                let chain = 1 + place / CHAIN_LEN;
                let start = side_start(chain)?;
                Some((chain, find(start, start + ROWS.len())?))
            }
            Some(_) => None,
        }
    }

    /// The effect chain that it belongs to, and the effect in it unless it is a setting of the
    /// chain itself.
    pub fn chain_and_effect(self) -> Option<(usize, Option<usize>)> {
        if Self::SPLIT_HERTZ.contains(&self) {
            return Some((0, None));
        }
        if let Some(chain) = self.chain_level() {
            return Some((chain, None));
        }
        let (chain, row) = self.effect_row()?;
        Some((chain, Some(row.effect)))
    }

    /// FX 1 or FX 2, if it is the level of one.
    fn chain_level(self) -> Option<usize> {
        (1..CHAINS).find(|c| Self::chain_end(*c).is_some_and(|[level, _]| level == self))
    }

    /// The part of a note it belongs to if it can be modulated. Switches, tables, modes and
    /// what steers the modulation itself cannot.
    pub fn part(self) -> Option<Part> {
        Some(match self {
            Self::SUB_OCTAVE | Self::SUB_LEVEL => Part::Sub,
            Self::NOISE_LEVEL => Part::Noise,
            Self::AMP_ATTACK | Self::AMP_DECAY | Self::AMP_SUSTAIN | Self::AMP_RELEASE => Part::Amp,
            Self::MASTER => Part::Master,
            _ if self.osc_param().is_some() => match self.osc_param()? {
                (
                    _,
                    OscParam::Enabled
                    | OscParam::Table
                    | OscParam::OwnTable
                    | OscParam::Warp
                    | OscParam::MoreTables
                    | OscParam::MoreWarps
                    | OscParam::Warp2
                    | OscParam::Kind
                    | OscParam::Root
                    | OscParam::LoopMode
                    | OscParam::Unison,
                ) => return None,
                (which, _) => Part::Oscillator(which),
            },
            _ if self.filter_place().is_some() => match self.filter_place()? {
                (_, 0 | 1) => return None,
                (which, _) => Part::Filter(which),
            },
            _ if Self::SPLIT_HERTZ.contains(&self) || self.chain_level().is_some() => Part::Effects,
            _ => {
                let (_, row) = self.effect_row()?;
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
/// Last place of a list that can still grow.
const LAST_KEPT: i32 = 63;
/// Names of the LFO modes. The order is part of saved sounds: never change it.
const LFO_MODES: [&str; 3] = ["Free", "Trigger", "Envelope"];

/// The parameters of a filter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FilterParams {
    /// On or off.
    pub enabled: ParamId,
    /// Kind and slope.
    pub kind: ParamId,
    /// Types that came later, see [`crate::Choice`].
    pub more_types: ParamId,
    /// Cutoff frequency.
    pub cutoff: ParamId,
    /// Peak at the cutoff frequency.
    pub resonance: ParamId,
    /// Distortion in front of it.
    pub drive: ParamId,
    /// How far the cutoff follows the keys.
    pub key_tracking: ParamId,
    /// Changes some of the types, see [`filter_morphs`](soundify_dsp::filter_morphs).
    pub morph: ParamId,
    /// Which sources go through it: oscillators A and B, sub oscillator, noise, oscillator C.
    pub sources: [ParamId; FILTER_SOURCES],
}

/// The parameters of the arpeggiator.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ArpParams {
    /// On or off.
    pub enabled: ParamId,
    /// Order of the notes.
    pub mode: ParamId,
    /// Length of a step.
    pub rate: ParamId,
    /// In how many octaves the keys play.
    pub octaves: ParamId,
    /// Length of the notes.
    pub gate: ParamId,
    /// Delay of every second step.
    pub swing: ParamId,
    /// Keys go on after they are released.
    pub hold: ParamId,
    /// Length of the pattern.
    pub steps: ParamId,
    /// Loudness of every step.
    pub levels: [ParamId; ARP_STEPS],
    /// Semitones added in every step.
    pub transpose: [ParamId; ARP_STEPS],
}

/// The parameters of the sequencer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClipParams {
    /// On or off.
    pub enabled: ParamId,
    /// The pattern that plays, counted from 1.
    pub pattern: ParamId,
    /// What starts it.
    pub start: ParamId,
    /// How fast it runs.
    pub speed: ParamId,
    /// Semitones added to every note.
    pub transpose: ParamId,
    /// Delay of every second sixteenth.
    pub swing: ParamId,
    /// It begins again at its end.
    pub looping: ParamId,
    /// It goes on after the key is released.
    pub hold: ParamId,
}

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
    /// Drawn shape, random or chaos.
    pub kind: ParamId,
    /// Time until it begins to move things.
    pub delay: ParamId,
    /// Time until it moves them as far as assigned.
    pub rise: ParamId,
    /// Rounds corners and jumps.
    pub smooth: ParamId,
}

/// Translates knob positions into the settings of the arpeggiator. Real-time safe.
pub(crate) fn arpeggiator(position: impl Fn(ParamId) -> f32) -> ArpSettings {
    let value = |id: ParamId| value_of(id, position(id));
    let p = ParamId::arpeggiator();
    ArpSettings {
        enabled: value(p.enabled) >= 0.5,
        mode: value(p.mode) as usize,
        beats: SYNC_RATES.get(value(p.rate) as usize).map_or(0.25, |r| r.1),
        octaves: value(p.octaves) as usize,
        gate: value(p.gate),
        swing: value(p.swing),
        hold: value(p.hold) >= 0.5,
        steps: value(p.steps) as usize,
        levels: p.levels.map(value),
        transpose: p.transpose.map(value),
    }
}

/// Translates knob positions into the settings of the sequencer and the index of the pattern.
/// Real-time safe.
pub(crate) fn sequencer(position: impl Fn(ParamId) -> f32) -> (ClipSettings, usize) {
    let value = |id: ParamId| value_of(id, position(id));
    let p = ParamId::sequencer();
    let settings = ClipSettings {
        enabled: value(p.enabled) >= 0.5,
        by_itself: value(p.start) >= 0.5,
        running: false,
        speed: value(p.speed) as usize,
        transpose: value(p.transpose) as i32,
        swing: value(p.swing),
        looping: value(p.looping) >= 0.5,
        hold: value(p.hold) >= 0.5,
    };
    (settings, (value(p.pattern) as usize).saturating_sub(1))
}

/// Translates knob positions into the settings of envelopes, LFOs and macros. `position` as
/// for [`patch`]. Shapes and assignments are left alone. Real-time safe.
pub(crate) fn set_sources(modulation: &mut Modulation, position: impl Fn(ParamId) -> f32) {
    let value = |id: ParamId| value_of(id, position(id));
    for (i, envelope) in modulation.envelopes.iter_mut().enumerate() {
        *envelope = envelope_settings(i + 1, value);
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
        lfo.kind = LfoKind::from_index(value(p.kind) as usize);
        lfo.delay = value(p.delay);
        lfo.rise = value(p.rise);
        lfo.smooth = value(p.smooth);
    }
    for (i, position) in modulation.macros.iter_mut().enumerate() {
        *position = value(ParamId::macro_knob(i));
    }
}

/// The settings of an envelope. `value` returns real values.
pub fn envelope_settings(number: usize, value: impl Fn(ParamId) -> f32) -> EnvelopeSettings {
    let [attack, decay, sustain, release] = ParamId::envelope(number).map(&value);
    let [delay, hold, curve] = ParamId::envelope_extras(number).map(&value);
    EnvelopeSettings {
        delay,
        attack,
        curve,
        hold,
        decay,
        sustain,
        release,
    }
}

/// Real value of a parameter. A host may send nonsense; it must not reach the filters and
/// phases.
pub(crate) fn value_of(id: ParamId, position: f32) -> f32 {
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
        _ => {
            if let Some((chain, row)) = id.effect_row().filter(|(_, r)| r.can_be_modulated()) {
                let effects = match chain.checked_sub(1) {
                    Some(side) => &mut patch.side_chains[side].effects,
                    None => &mut patch.effects,
                };
                (row.set)(effects, value);
            }
            if let Some(chain) = id.chain_level() {
                patch.side_chains[chain - 1].level = value;
            }
            if let Some(which) = ParamId::SPLIT_HERTZ.iter().position(|i| *i == id) {
                patch.split.hertz[which] = value;
            }
            if let Some((which, place)) = id.filter_place() {
                let filter = &mut patch.filters[which];
                match place {
                    2 => filter.cutoff_hz = value,
                    3 => filter.resonance = value,
                    4 => filter.drive = value,
                    5 => filter.key_tracking = value,
                    FILTER_MORPH => filter.morph = value,
                    _ => {}
                }
            }
            let Some((which, param)) = id.osc_param() else {
                return;
            };
            let osc = &mut patch.oscillators[which];
            match param {
                OscParam::Position => osc.position = value,
                OscParam::WarpAmount => osc.warp_amount = value,
                OscParam::Warp2Amount => osc.warp_2_amount = value,
                OscParam::Octave => osc.octave = value as i32,
                OscParam::Semitones => osc.semitones = value as i32,
                OscParam::Fine => osc.fine_cents = value,
                OscParam::Pitch => osc.pitch = value,
                OscParam::Detune => osc.detune_cents = value,
                OscParam::Blend => osc.blend = value,
                OscParam::Width => osc.width = value,
                OscParam::Pan => osc.pan = value,
                OscParam::Level => osc.level = value,
                OscParam::Start => osc.sample.start = value,
                OscParam::End => osc.sample.end = value,
                OscParam::LoopStart => osc.sample.loop_start = value,
                OscParam::GrainSize => osc.sample.grain_seconds = value,
                OscParam::GrainRate => osc.sample.grain_rate = value,
                OscParam::Spray => osc.sample.spray = value,
                OscParam::Scan => osc.sample.scan = value,
                OscParam::Scatter => osc.sample.scatter = 0.01 * value,
                OscParam::Stretch => osc.sample.stretch = value,
                OscParam::Shift => osc.sample.shift = value,
                OscParam::Clean => osc.sample.clean = value,
                OscParam::Smear => osc.sample.smear = value,
                OscParam::Enabled
                | OscParam::Table
                | OscParam::OwnTable
                | OscParam::Warp
                | OscParam::MoreTables
                | OscParam::MoreWarps
                | OscParam::Warp2
                | OscParam::Unison
                | OscParam::Kind
                | OscParam::Root
                | OscParam::LoopMode => {}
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
        let warp = |which| WarpMode::from_index(Choice::warp(o, which).get(&position));
        OscillatorSettings {
            enabled: value(OscParam::Enabled) >= 0.5,
            table: Choice::table(o).get(&position),
            own_table: value(OscParam::OwnTable) >= 0.5,
            position: value(OscParam::Position),
            warp: warp(0),
            warp_amount: value(OscParam::WarpAmount),
            warp_2: warp(1),
            warp_2_amount: value(OscParam::Warp2Amount),
            octave: value(OscParam::Octave) as i32,
            semitones: value(OscParam::Semitones) as i32,
            fine_cents: value(OscParam::Fine),
            pitch: value(OscParam::Pitch),
            unison: value(OscParam::Unison) as usize,
            detune_cents: value(OscParam::Detune),
            blend: value(OscParam::Blend),
            width: value(OscParam::Width),
            pan: value(OscParam::Pan),
            level: value(OscParam::Level),
            // Places kept for later kinds and modes do the same as the last one.
            kind: (value(OscParam::Kind) as usize).min(OSCILLATOR_KINDS.len() - 1),
            sample: SampleSettings {
                root: value(OscParam::Root),
                start: value(OscParam::Start),
                end: value(OscParam::End),
                loop_mode: (value(OscParam::LoopMode) as usize).min(LOOP_MODES.len() - 1),
                loop_start: value(OscParam::LoopStart),
                grain_seconds: value(OscParam::GrainSize),
                grain_rate: value(OscParam::GrainRate),
                spray: value(OscParam::Spray),
                scan: value(OscParam::Scan),
                scatter: 0.01 * value(OscParam::Scatter),
                stretch: value(OscParam::Stretch),
                shift: value(OscParam::Shift),
                clean: value(OscParam::Clean),
                smear: value(OscParam::Smear),
            },
        }
    };
    let effects = |chain: usize| {
        let mut effects = EffectSettings::default();
        for (id, row) in ParamId::effect_rows(chain) {
            (row.set)(&mut effects, value(id));
        }
        let places = std::array::from_fn(|i| value(ParamId::effect_place(chain, i)) as usize);
        effects.order = effect_order(&places);
        effects
    };
    Patch {
        effects: effects(0),
        side_chains: std::array::from_fn(|side| {
            let end = ParamId::chain_end(side + 1).map(|ids| ids.map(value));
            let [level, into_main] = end.unwrap_or([1.0, 0.0]);
            SideChain {
                effects: effects(side + 1),
                level,
                into_main: into_main >= 0.5,
            }
        }),
        split: SplitSettings {
            mode: (value(ParamId::SPLIT_MODE) as usize).min(SPLIT_MODES.len() - 1),
            hertz: ParamId::SPLIT_HERTZ.map(value),
        },
        // Places kept for later chains lead to the main one.
        outputs: std::array::from_fn(|place| {
            let chain = value(ParamId::output(place)) as usize;
            if chain < CHAINS {
                chain
            } else {
                0
            }
        }),
        oscillators: Oscillator::ALL.map(oscillator),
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
        filters: std::array::from_fn(|which| {
            let p = ParamId::filter(which);
            FilterSettings {
                enabled: value(p.enabled) >= 0.5,
                kind: Choice::filter(which).get(&position),
                cutoff_hz: value(p.cutoff),
                resonance: value(p.resonance),
                drive: value(p.drive),
                key_tracking: value(p.key_tracking),
                morph: value(p.morph),
                sources: p.sources.map(|id| value(id) >= 0.5),
            }
        }),
        filters_in_series: value(ParamId::FILTER_SERIES) >= 0.5,
        amp_envelope: envelope_settings(0, value),
        master_gain: value(ParamId::MASTER),
        bend_range: value(ParamId::BEND_RANGE),
        voicing: VoicingSettings {
            mono: value(ParamId::MONO) >= 0.5,
            legato: value(ParamId::LEGATO) >= 0.5,
            glide_seconds: value(ParamId::GLIDE),
            glide_always: value(ParamId::GLIDE_ALWAYS) >= 0.5,
        },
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
        assert_eq!(key(ParamId::MONO), "voice_mono");
        assert_eq!(key(ParamId::GLIDE_ALWAYS), "voice_glide_always");
        assert_eq!(key(ParamId::FILTER_ENABLED), "filter_enabled");
        assert_eq!(key(ParamId::FILTER_CUTOFF), "filter_cutoff");
        assert_eq!(key(ParamId::FILTER_RESONANCE), "filter_resonance");
        assert_eq!(key(ParamId::FILTER_SERIES), "filter_2_series");
        for (which, prefix) in ["filter", "filter_2"].iter().enumerate() {
            let p = ParamId::filter(which);
            let sources = ["osc_a", "osc_b", "sub", "noise", "osc_c"];
            assert_eq!(p.sources.map(key), sources.map(|s| format!("{prefix}_{s}")));
            assert_eq!(key(p.enabled), format!("{prefix}_enabled"));
            assert_eq!(key(p.kind), format!("{prefix}_type"));
            assert_eq!(key(p.cutoff), format!("{prefix}_cutoff"));
            assert_eq!(key(p.key_tracking), format!("{prefix}_key_tracking"));
        }
        let c = Oscillator::C;
        assert_eq!(key(ParamId::osc(c, OscParam::Enabled)), "osc_c_enabled");
        assert_eq!(key(ParamId::osc(c, OscParam::OwnTable)), "osc_c_own_table");
        let arp = ParamId::arpeggiator();
        assert_eq!(key(arp.enabled), "arp_enabled");
        assert_eq!(key(arp.steps), "arp_steps");
        assert_eq!(key(arp.levels[0]), "arp_level_1");
        assert_eq!(key(arp.transpose[15]), "arp_semitones_16");
        for o in Oscillator::ALL {
            let letter = o.letter().to_lowercase();
            for (param, name) in [
                (OscParam::MoreTables, "more_tables"),
                (OscParam::MoreWarps, "more_warps"),
                (OscParam::Warp2, "warp_2"),
                (OscParam::Warp2Amount, "warp_2_amount"),
                (OscParam::Kind, "kind"),
                (OscParam::Scatter, "scatter"),
                (OscParam::Stretch, "stretch"),
                (OscParam::Smear, "smear"),
                (OscParam::Pitch, "pitch"),
            ] {
                assert_eq!(key(ParamId::osc(o, param)), format!("osc_{letter}_{name}"));
            }
        }
        assert_eq!(key(ParamId::filter(0).more_types), "filter_more_types");
        assert_eq!(key(ParamId::filter(1).more_types), "filter_2_more_types");
        assert_eq!(key(ParamId::filter(0).morph), "filter_morph");
        assert_eq!(key(ParamId::filter(1).morph), "filter_2_morph");
        // What was released keeps its place.
        assert_eq!(key(ParamId(AFTER_ORDER - 1)), "fx_order_9");
        assert_eq!(ParamId::envelope(0)[3], ParamId::AMP_RELEASE);
        assert_eq!(key(ParamId::envelope(1)[0]), "env_2_attack");
        assert_eq!(key(ParamId::envelope(2)[3]), "env_3_release");
        assert_eq!(key(ParamId::lfo(0).rate), "lfo_1_rate");
        assert_eq!(key(ParamId::lfo(3).mode), "lfo_4_mode");
        assert_eq!(key(ParamId::macro_knob(3)), "macro_4");
        assert_eq!(key(ParamId(AFTER_SAMPLES - 1)), "osc_c_scatter");
        assert_eq!(key(ParamId::envelope(3)[0]), "env_4_attack");
        assert_eq!(key(ParamId::macro_knob(4)), "macro_5");
        assert_eq!(key(ParamId::macro_knob(7)), "macro_8");
        assert_eq!(key(ParamId::envelope_extras(0)[0]), "amp_delay");
        assert_eq!(key(ParamId::envelope_extras(3)[2]), "env_4_curve");
        for i in 0..LFO_COUNT {
            let (p, name) = (ParamId::lfo(i), format!("lfo_{}", i + 1));
            assert_eq!(key(p.rate), format!("{name}_rate"));
            assert_eq!(key(p.mode), format!("{name}_mode"));
            assert_eq!(key(p.kind), format!("{name}_kind"));
            assert_eq!(key(p.smooth), format!("{name}_smooth"));
        }
        assert_eq!(
            key(ParamId::effect(0, 0).next().unwrap()),
            "fx_hyper_enabled"
        );
        assert_eq!(key(ParamId::effect(0, 8).next().unwrap()), "fx_eq_enabled");
        for which in 0..EFFECTS {
            let first = ParamId::effect(0, which).next().unwrap();
            assert!(key(first).ends_with("_enabled"));
        }
        assert_eq!(key(ParamId::effect_place(0, 8)), "fx_order_9");
        assert_eq!(key(ParamId::effect_place(0, 9)), "fx_order_10");
        assert_eq!(key(ParamId(AFTER_LFO_EXTRAS - 1)), "lfo_10_smooth");
        assert_eq!(key(ParamId(AFTER_LFO_EXTRAS)), "fx_reverb_type");
        for (chain, name) in (1..CHAINS).map(|c| (c, format!("fx_{c}"))) {
            for which in 0..EFFECTS {
                let own = ParamId::effect(chain, which);
                for (own, main) in own.zip(ParamId::effect(0, which)) {
                    let wanted = key(main).replacen("fx", &name, 1);
                    assert_eq!(key(own), wanted);
                    let group = format!("FX {chain} {}", main.spec().group);
                    assert_eq!(own.spec().group, group);
                }
            }
            let place = ParamId::effect_place(chain, 11);
            assert_eq!(key(place), format!("{name}_order_12"));
            let [level, into_main] = ParamId::chain_end(chain).unwrap();
            assert_eq!(key(level), format!("{name}_level"));
            assert_eq!(key(into_main), format!("{name}_into_main"));
        }
        assert_eq!(key(ParamId::SPLIT_MODE), "fx_split");
        assert_eq!(key(ParamId::SPLIT_HERTZ[1]), "fx_split_high");
        assert_eq!(key(ParamId::output(0)), "osc_a_output");
        assert_eq!(key(ParamId::output(6)), "filter_2_output");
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
