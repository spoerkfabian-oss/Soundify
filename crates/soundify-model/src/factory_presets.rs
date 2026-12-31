//! The sounds that come with Soundify. They are written as text with the names and values that
//! the interface shows, see `presets/README.md`.

use std::sync::{Arc, OnceLock};

use soundify_dsp::{Clip, ClipNote, LfoPoint, LfoShape, ModSource, LFO_SHAPES, ROOM_NAMES};

use crate::choices::Choice;
use crate::instrument_store::{InstrumentChoice, InstrumentSource};
use crate::matrix::{source_key, Assignment};
use crate::own_room::OwnRoom;
use crate::params::{Oscillator, ParamId};
use crate::preset::{Preset, Snapshot};
use crate::shared::SharedState;
use crate::store::{ParamAccess, ParamStore};

const TEXTS: [&str; 7] = [
    include_str!("../presets/bass.txt"),
    include_str!("../presets/lead.txt"),
    include_str!("../presets/pad.txt"),
    include_str!("../presets/pluck_and_keys.txt"),
    include_str!("../presets/orchestra.txt"),
    include_str!("../presets/rhythm.txt"),
    include_str!("../presets/effects_and_drums.txt"),
];

/// Measured volumes in decibels: `name|volume`.
const LOUDNESS: &str = include_str!("../presets/loudness.txt");

/// Every sound begins as the start sound with these changes; only the first one is the start
/// sound itself.
const BASE: &str = "a_unison 1; a_position 0 %";

/// A source, what it moves how far, and the switch without which it is left out.
const EXTRAS: [(&str, &str, &str); 5] = [
    ("macro_1", "filter_cutoff 35 %", "filter_enabled"),
    ("mod_wheel", "filter_cutoff 25 %", "filter_enabled"),
    ("macro_2", "fx_reverb_mix 50 %", "fx_reverb_enabled"),
    ("macro_3", "fx_delay_mix 40 %", "fx_delay_enabled"),
    (
        "macro_4",
        "fx_distortion_drive 50 %",
        "fx_distortion_enabled",
    ),
];

/// A sound that comes with Soundify.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FactoryPreset {
    /// Its group.
    pub category: &'static str,
    /// Its name. Unique.
    pub name: &'static str,
    settings: &'static str,
}

/// All of them, by category.
pub fn factory_presets() -> &'static [FactoryPreset] {
    static ALL: OnceLock<Vec<FactoryPreset>> = OnceLock::new();
    ALL.get_or_init(|| TEXTS.iter().flat_map(|text| read(text)).collect())
}

fn read(text: &'static str) -> Vec<FactoryPreset> {
    let mut out = Vec::new();
    // The part before the first one is empty.
    for part in text.split("\n# ").skip(1) {
        let mut sounds = part.split("\n- ");
        let category = sounds.next().unwrap_or_default().trim();
        for sound in sounds {
            let (name, settings) = sound.split_once('\n').unwrap_or((sound, ""));
            out.push(FactoryPreset {
                category,
                name: name.trim(),
                settings,
            });
        }
    }
    out
}

impl FactoryPreset {
    /// The sound itself.
    pub fn preset(&self) -> Preset {
        self.build().0
    }

    /// The sound, and the settings that make no sense.
    fn build(&self) -> (Preset, Vec<String>) {
        let writer = Writer::default();
        let start = self.settings.trim().is_empty();
        let base = if start { "" } else { BASE };
        let all = base.split(';').chain(self.settings.split([';', '\n']));
        let all = all.map(str::trim).filter(|s| !s.is_empty());
        let wrong = all.filter(|s| writer.apply(s).is_none());
        let mut wrong: Vec<String> = wrong.map(str::to_owned).collect();
        for (source, target, switch) in EXTRAS {
            if param(switch).is_some_and(|id| writer.params.get(id) >= 0.5) {
                wrong.extend(
                    writer
                        .assign(source, target)
                        .is_none()
                        .then(|| target.into()),
                );
            }
        }
        let mut volumes = LOUDNESS.lines().filter_map(|l| l.split_once('|'));
        if let Some((_, volume)) = volumes.find(|(name, _)| *name == self.name) {
            // The volume knob stays where the user expects it if something has to be louder.
            let softer = volume.starts_with('-');
            let knob = if softer { "master" } else { "fx_utility_gain" };
            writer.switch_on(knob);
            wrong.extend(writer.set(knob, volume).is_none().then(|| volume.into()));
        }
        writer.shared.set_preset_name(self.name);
        (
            Snapshot::take(&writer.params, &writer.shared).to_preset(),
            wrong,
        )
    }
}

#[derive(Default)]
struct Writer {
    params: ParamStore,
    shared: SharedState,
}

/// Short names of the sections.
const SHORT: [(&str, &str); 15] = [
    ("a_", "osc_a_"),
    ("b_", "osc_b_"),
    ("c_", "osc_c_"),
    ("f_", "filter_"),
    ("g_", "filter_2_"),
    ("e_", "env_2_"),
    ("hyp_", "fx_hyper_"),
    ("dist_", "fx_distortion_"),
    ("fla_", "fx_flanger_"),
    ("pha_", "fx_phaser_"),
    ("cho_", "fx_chorus_"),
    ("del_", "fx_delay_"),
    ("comp_", "fx_compressor_"),
    ("rev_", "fx_reverb_"),
    ("eq_", "fx_eq_"),
];

fn long(name: &str) -> String {
    let short = SHORT.iter().find(|(short, _)| name.starts_with(short));
    short.map_or(name.to_owned(), |(short, long)| {
        name.replacen(short, long, 1)
    })
}

fn param(key: &str) -> Option<ParamId> {
    ParamId::all().find(|id| id.spec().key == key)
}

impl Writer {
    /// Applies one setting: `name value`, or `source > name depth`.
    fn apply(&self, setting: &str) -> Option<()> {
        if let Some((source, target)) = setting.split_once('>') {
            return self.assign(source.trim(), target.trim());
        }
        let (name, value) = setting.split_once(' ')?;
        let (name, value) = (long(name), value.trim());
        self.switch_on(&name);
        if name == "clip" {
            return self.clip(value);
        }
        if name == "room" {
            let which = ROOM_NAMES.iter().position(|n| *n == value)?;
            let room = OwnRoom::BuiltIn(which);
            self.shared.room().set(Some(Arc::new(room)));
            return self.set("fx_convolver_enabled", "On");
        }
        for (which, oscillator) in Oscillator::ALL.into_iter().enumerate() {
            let part = name.strip_prefix(&format!("osc_{}_", ["a", "b", "c"][which]));
            match part {
                Some("table") => return choose(&self.params, Choice::table(oscillator), value),
                Some("warp") => return choose(&self.params, Choice::warp(oscillator, 0), value),
                Some("instrument") => {
                    let choice = InstrumentChoice {
                        name: value.to_owned(),
                        source: InstrumentSource::BuiltIn(value.to_lowercase()),
                    };
                    self.shared.instruments().set(which, Some(choice));
                    return self.set(
                        &format!("osc_{}_kind", ["a", "b", "c"][which]),
                        "Instrument",
                    );
                }
                _ => {}
            }
        }
        match name.as_str() {
            "filter_type" => return choose(&self.params, Choice::filter(0), value),
            "filter_2_type" => return choose(&self.params, Choice::filter(1), value),
            _ => {}
        }
        if let Some((lfo, part)) = name.strip_prefix("lfo_").and_then(|n| n.split_once('_')) {
            let lfo = lfo.parse::<usize>().ok()?.checked_sub(1)?;
            let shape = match part {
                "shape" => LfoShape::ready_made(LFO_SHAPES.iter().position(|n| *n == value)?),
                "steps" => steps(value)?,
                _ => return self.set(&name, value),
            };
            self.shared.matrix().set_shape(lfo, shape);
            return Some(());
        }
        self.set(&name, value)
    }

    fn set(&self, key: &str, value: &str) -> Option<()> {
        let id = param(key)?;
        self.params.change(id, id.spec().parse(value)?);
        Some(())
    }

    /// Whoever sets a value of a section wants to hear it.
    fn switch_on(&self, name: &str) {
        let parts: Vec<&str> = name.split('_').collect();
        let section = match parts.as_slice() {
            ["osc", which, ..] => format!("osc_{which}"),
            ["filter", "2", ..] => "filter_2".into(),
            ["fx", chain @ ("1" | "2"), effect, ..] => format!("fx_{chain}_{effect}"),
            ["fx", effect, ..] => format!("fx_{effect}"),
            [section, ..] => (*section).into(),
            [] => return,
        };
        // Not every section has a switch.
        let _ = self.set(&format!("{section}_enabled"), "On");
    }

    /// `name depth`: a part of the whole way in percent. With `one way` or `both ways`.
    fn assign(&self, source: &str, target: &str) -> Option<()> {
        let source = ModSource::all().find(|s| source_key(*s) == source)?;
        let (name, depth) = target.split_once(' ')?;
        let target = param(&long(name)).filter(|t| t.part().is_some())?;
        let mut a = Assignment::new(source, target);
        let depth = match (
            depth.strip_suffix("one way"),
            depth.strip_suffix("both ways"),
        ) {
            (Some(depth), _) => {
                a.bipolar = false;
                depth
            }
            (_, Some(depth)) => {
                a.bipolar = true;
                depth
            }
            _ => depth,
        };
        a.depth = depth.trim().strip_suffix('%')?.trim().parse::<f32>().ok()? / 100.0;
        let mut fits = false;
        self.shared.matrix().edit(|all| {
            all.push(a);
            fits = true;
        });
        fits.then_some(())
    }

    /// `pattern bars: start length semitones velocity, ...` in sixteenths and percent.
    fn clip(&self, text: &str) -> Option<()> {
        let (head, notes) = text.split_once(':')?;
        let (pattern, bars) = head.split_once(' ')?;
        let notes: Option<Vec<ClipNote>> = notes
            .split(',')
            .map(|note| {
                let numbers: Result<Vec<f32>, _> =
                    note.split_whitespace().map(str::parse).collect();
                let [start, length, semitones, velocity] = numbers.ok()?.try_into().ok()?;
                Some(ClipNote {
                    start: start / 4.0,
                    length: length / 4.0,
                    note: (60.0 + semitones) as u8,
                    velocity: velocity / 100.0,
                    chance: 1.0,
                })
            })
            .collect();
        let clip = Clip::new(notes?, 4 * bars.trim().parse::<usize>().ok()?);
        let pattern = pattern.parse::<usize>().ok()?.checked_sub(1)?;
        self.shared.clips().set(pattern, Arc::new(clip));
        self.set("seq_enabled", "On")
    }
}

fn choose(params: &ParamStore, choice: Choice, name: &str) -> Option<()> {
    choice.set(params, choice.names().iter().position(|n| *n == name)?);
    Some(())
}

/// Equally long steps with these heights in percent.
fn steps(text: &str) -> Option<LfoShape> {
    let heights: Result<Vec<f32>, _> = text.split_whitespace().map(str::parse).collect();
    let heights = heights.ok()?;
    let point = |i: usize, y: f32| LfoPoint {
        x: i as f32 / heights.len() as f32,
        y: y / 100.0,
        bend: 0.0,
    };
    let both = |(i, y): (usize, &f32)| [point(i, *y), point(i + 1, *y)];
    let points: Vec<_> = heights.iter().enumerate().flat_map(both).collect();
    Some(LfoShape::new(&points))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn every_setting_of_every_sound_makes_sense() {
        let (mut names, mut all_wrong) = (BTreeSet::new(), Vec::new());
        for sound in factory_presets() {
            let (_, wrong) = sound.build();
            all_wrong.extend(wrong.into_iter().map(|w| (sound.name, w)));
            assert!(names.insert(sound.name), "{} twice", sound.name);
        }
        assert_eq!(all_wrong, []);
    }

    #[test]
    fn the_first_one_is_the_start_sound() {
        let start = Snapshot::take(&ParamStore::default(), &SharedState::default()).to_preset();
        let mut first = factory_presets()[0].preset();
        assert_eq!(first.name(), "Init");
        first.fields.remove("preset_name");
        assert_eq!(first, start);
    }

    #[test]
    fn nonsense_is_noticed() {
        let writer = Writer::default();
        for bad in [
            "a_table None",
            "a_level",
            "gone 3",
            "lfo_1 > gone 3 %",
            "x > a_level 3 %",
            "lfo_1 > a_level 3",
            "lfo_0_shape Sine",
            "lfo_1_steps x",
            "clip 1 1",
            "clip 1 1: 3",
            "clip 0 1: 0 1 0 100",
            "room ?",
            "lfo_1 > a_level",
        ] {
            assert_eq!(writer.apply(bad), None, "{bad}");
        }
    }
}
