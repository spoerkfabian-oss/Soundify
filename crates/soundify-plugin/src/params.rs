//! Offers the parameters of `soundify-model` to the DAW.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use nih_plug::prelude::*;
use nih_plug::wrapper::state::ParamValue;
use nih_plug_egui::EguiState;
use soundify_dsp::OSCILLATOR_COUNT;
use soundify_model::{Curve, ParamAccess, ParamId, ParamSpec, SharedState};
use soundify_ui::EDITOR_SIZE;

/// One parameter as the DAW sees it.
enum HostParam {
    /// Continuous. The DAW stores the knob position (0 to 1).
    Smooth(FloatParam),
    /// Whole numbers. The DAW stores the number.
    Stepped(IntParam),
}

impl HostParam {
    fn new(spec: &'static ParamSpec) -> Self {
        match spec.curve {
            Curve::Steps { min, max } => Self::Stepped(
                IntParam::new(
                    &spec.name,
                    spec.curve.value(spec.default) as i32,
                    IntRange::Linear { min, max },
                )
                .with_value_to_string(Arc::new(|v| spec.format.text(v as f32)))
                .with_string_to_value(Arc::new(|t| spec.format.parse(t).map(|v| v as i32))),
            ),
            Curve::Linear { .. } | Curve::Power { .. } | Curve::Exponential { .. } => Self::Smooth(
                FloatParam::new(
                    &spec.name,
                    spec.default,
                    FloatRange::Linear { min: 0.0, max: 1.0 },
                )
                .with_value_to_string(Arc::new(|p| spec.text(p)))
                .with_string_to_value(Arc::new(|t| spec.parse(t))),
            ),
        }
    }

    fn pointer(&self) -> ParamPtr {
        match self {
            Self::Smooth(p) => p.as_ptr(),
            Self::Stepped(p) => p.as_ptr(),
        }
    }

    /// Knob position including modulation by the DAW.
    fn modulated(&self) -> f32 {
        match self {
            Self::Smooth(p) => p.modulated_normalized_value(),
            Self::Stepped(p) => p.modulated_normalized_value(),
        }
    }

    /// Knob position as set by hand or automation.
    fn position(&self) -> f32 {
        match self {
            Self::Smooth(p) => p.unmodulated_normalized_value(),
            Self::Stepped(p) => p.unmodulated_normalized_value(),
        }
    }
}

/// All parameters in the order of [`ParamId::all`], and the state of the window.
pub struct SynthParams {
    /// Never changes after creation: the DAW holds pointers to the entries.
    list: Box<[HostParam]>,
    pub window: Arc<EguiState>,
    /// Holds the own wavetables, which the DAW saves together with the parameters.
    shared: Arc<SharedState>,
    /// Place of the parameter whose knob is being dragged, or [`NONE`].
    dragged: AtomicUsize,
}

/// Names of the own wavetables of the oscillators in DAW projects. Never change them.
const OWN_TABLES: [&str; OSCILLATOR_COUNT] = [
    "osc_a_own_table_data",
    "osc_b_own_table_data",
    "osc_c_own_table_data",
];

/// The same for the recordings.
const SAMPLES: [&str; OSCILLATOR_COUNT] = [
    "osc_a_sample_data",
    "osc_b_sample_data",
    "osc_c_sample_data",
];

/// The same for the instruments: only where they are.
const INSTRUMENTS: [&str; OSCILLATOR_COUNT] =
    ["osc_a_instrument", "osc_b_instrument", "osc_c_instrument"];

/// Name of the modulation matrix in DAW projects. Never change it.
const MATRIX: &str = "modulation_data";
const ROOM: &str = "room_data";
const CLIPS: &str = "clip_data";

const NONE: usize = usize::MAX;

impl SynthParams {
    /// All parameters at their defaults.
    pub fn new(shared: Arc<SharedState>) -> Self {
        Self {
            list: ParamId::all().map(|id| HostParam::new(id.spec())).collect(),
            window: EguiState::from_size(EDITOR_SIZE.x as u32, EDITOR_SIZE.y as u32),
            shared,
            dragged: AtomicUsize::new(NONE),
        }
    }

    /// The parameter whose knob movement has begun but not ended. Forgets it.
    pub fn take_dragged(&self) -> Option<ParamPtr> {
        let index = self.dragged.swap(NONE, Ordering::Relaxed);
        self.list.get(index).map(HostParam::pointer)
    }

    /// Knob position including modulation by the DAW. Real-time safe.
    pub fn position(&self, id: ParamId) -> f32 {
        self.list[id.index()].modulated()
    }
}

// SAFETY: the pointers lead into `list`, a boxed slice that is never replaced or resized, so
// they are valid as long as `self`, which is what the trait demands.
#[allow(unsafe_code)]
unsafe impl Params for SynthParams {
    fn param_map(&self) -> Vec<(String, ParamPtr, String)> {
        ParamId::all()
            .zip(&self.list)
            .map(|(id, param)| {
                let spec = id.spec();
                (spec.key.clone(), param.pointer(), spec.group.to_owned())
            })
            .collect()
    }

    fn serialize_fields(&self) -> BTreeMap<String, String> {
        let own = self.shared.own_tables();
        let samples = self.shared.own_samples();
        let matrix = self.shared.matrix().save();
        let room = self.shared.room().save();
        let clips = self.shared.clips().save();
        let recordings = (0..OSCILLATOR_COUNT)
            .zip(SAMPLES)
            .filter_map(|(which, key)| Some((key.to_owned(), samples.save(which)?)));
        let instruments = (0..OSCILLATOR_COUNT)
            .zip(INSTRUMENTS)
            .filter_map(|(i, key)| Some((key.to_owned(), self.shared.instruments().save(i)?)));
        (0..OSCILLATOR_COUNT)
            .zip(OWN_TABLES)
            .filter_map(|(which, key)| Some((key.to_owned(), own.save(which)?)))
            .chain(recordings)
            .chain(instruments)
            .chain(matrix.map(|text| (MATRIX.to_owned(), text)))
            .chain(room.map(|text| (ROOM.to_owned(), text)))
            .chain(clips.map(|text| (CLIPS.to_owned(), text)))
            .collect()
    }

    fn deserialize_fields(&self, saved: &BTreeMap<String, String>) {
        for (which, key) in OWN_TABLES.into_iter().enumerate() {
            // Also without one: the table of the sound before must not stay.
            let text = saved.get(key).map(String::as_str);
            if let Err(e) = self.shared.own_tables().load(which, text) {
                nih_error!("{key}: {e}");
            }
        }
        for (which, key) in SAMPLES.into_iter().enumerate() {
            let text = saved.get(key).map(String::as_str);
            if let Err(e) = self.shared.own_samples().load(which, text) {
                nih_error!("{key}: {e}");
            }
        }
        for (which, key) in INSTRUMENTS.into_iter().enumerate() {
            let text = saved.get(key).map(String::as_str);
            if let Err(e) = self.shared.instruments().load(which, text) {
                nih_error!("{key}: {e}");
            }
        }
        let text = saved.get(MATRIX).map(String::as_str);
        if let Err(e) = self.shared.matrix().load(text) {
            nih_error!("{MATRIX}: {e}");
        }
        let text = saved.get(ROOM).map(String::as_str);
        if let Err(e) = self.shared.room().load(text) {
            nih_error!("{ROOM}: {e}");
        }
        let text = saved.get(CLIPS).map(String::as_str);
        if let Err(e) = self.shared.clips().load(text) {
            nih_error!("{CLIPS}: {e}");
        }
    }
}

/// Gives parameters that an older version did not save yet their defaults. nih-plug would
/// leave them as they were in the sound before.
pub fn add_missing(state: &mut PluginState) {
    for id in ParamId::all() {
        let spec = id.spec();
        let default = || match HostParam::new(spec) {
            HostParam::Smooth(p) => ParamValue::F32(p.default_plain_value()),
            HostParam::Stepped(p) => ParamValue::I32(p.default_plain_value()),
        };
        state.params.entry(spec.key.clone()).or_insert_with(default);
    }
}

/// Lets the interface change the DAW's parameters.
pub struct HostParams<'a> {
    pub params: &'a SynthParams,
    pub setter: &'a ParamSetter<'a>,
}

// SAFETY (all three calls): the pointer comes from the running plugin's own parameter list,
// which outlives the window.
#[allow(unsafe_code)]
impl ParamAccess for HostParams<'_> {
    fn get(&self, id: ParamId) -> f32 {
        self.params.list[id.index()].position()
    }

    fn begin(&self, id: ParamId) {
        let pointer = self.params.list[id.index()].pointer();
        self.params.dragged.store(id.index(), Ordering::Relaxed);
        unsafe { self.setter.raw_context.raw_begin_set_parameter(pointer) };
    }

    fn set(&self, id: ParamId, position: f32) {
        let pointer = self.params.list[id.index()].pointer();
        unsafe {
            self.setter
                .raw_context
                .raw_set_parameter_normalized(pointer, position);
        }
    }

    fn end(&self, id: ParamId) {
        let pointer = self.params.list[id.index()].pointer();
        self.params.dragged.store(NONE, Ordering::Relaxed);
        unsafe { self.setter.raw_context.raw_end_set_parameter(pointer) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use soundify_dsp::{Clip, ModSource};
    use soundify_model::{patch, InstrumentChoice, InstrumentSource, OwnRoom, OwnSample, OwnTable};

    #[test]
    fn the_daw_starts_with_the_same_sound_as_the_app() {
        assert_eq!(
            patch(|id| SynthParams::new(Default::default()).position(id)),
            patch(|id| id.spec().default)
        );
    }

    #[test]
    fn the_daw_shows_the_same_text_as_the_interface() {
        let params = SynthParams::new(Default::default());
        for (id, param) in ParamId::all().zip(&params.list) {
            for position in [0.0, 0.3, 1.0] {
                let text = match param {
                    HostParam::Smooth(p) => p.normalized_value_to_string(position, true),
                    HostParam::Stepped(p) => p.normalized_value_to_string(position, true),
                };
                assert_eq!(text, id.spec().text(position), "{}", id.spec().key);
            }
        }
    }

    #[test]
    fn a_daw_project_keeps_the_own_wavetables() {
        let new = || {
            let shared = Arc::new(SharedState::default());
            (SynthParams::new(shared.clone()), shared)
        };
        let (saved, shared) = new();
        let table = Arc::new(OwnTable::new("Mine", &[vec![1.0, -1.0]]));
        shared.own_tables().set(1, Some(table));
        let project = saved.serialize_fields();
        assert_eq!(project.len(), 1);
        shared
            .matrix()
            .assign(ModSource::Lfo(0), ParamId::FILTER_CUTOFF);
        let project = saved.serialize_fields();
        assert_eq!(project.len(), 2);
        let sample = Arc::new(OwnSample::new("Voice", 44_100, vec![[0.5, -0.5]; 9]));
        shared.own_samples().set(2, Some(sample));
        let project = saved.serialize_fields();
        assert_eq!(project.len(), 3);
        shared.room().set(Some(Arc::new(OwnRoom::BuiltIn(4))));
        let project = saved.serialize_fields();
        assert_eq!(project.len(), 4);
        shared.clips().set(3, Arc::new(Clip::new(Vec::new(), 8)));
        let project = saved.serialize_fields();
        assert_eq!(project.len(), 5);
        let kalimba = InstrumentChoice {
            name: "Kalimba".into(),
            source: InstrumentSource::Catalog("kalimba".into()),
        };
        shared.instruments().set(1, Some(kalimba.clone()));
        let project = saved.serialize_fields();
        assert_eq!(project.len(), 6);

        let (loaded, shared) = new();
        loaded.deserialize_fields(&project);
        assert_eq!(shared.own_tables().get(1).unwrap().name(), "Mine");
        assert_eq!(shared.own_samples().get(2).unwrap().name(), "Voice");
        assert_eq!(shared.instruments().choice(1), Some(kalimba));
        assert_eq!(shared.matrix().assignments().len(), 1);
        assert_eq!(shared.room().get().name(), "Cathedral");
        assert_eq!(shared.clips().get(3).beats(), 8);
        assert_eq!(loaded.serialize_fields(), project);
        // A project without own tables, and a damaged one.
        let damaged = [(OWN_TABLES[1].to_owned(), "?".to_owned())].into();
        for other in [BTreeMap::new(), damaged] {
            loaded.deserialize_fields(&project);
            loaded.deserialize_fields(&other);
            assert!(shared.own_tables().get(1).is_none());
            assert!(shared.own_samples().get(2).is_none());
            assert!(shared.instruments().choice(1).is_none());
            assert!(shared.matrix().assignments().is_empty());
            assert_eq!(*shared.room().get(), OwnRoom::default());
            assert_eq!(shared.clips().save(), None);
        }
    }

    #[test]
    fn a_project_of_an_older_version_gets_defaults_for_newer_parameters() {
        let mut state = PluginState {
            version: String::new(),
            params: [("osc_a_octave".to_owned(), ParamValue::I32(2))].into(),
            fields: BTreeMap::new(),
        };
        add_missing(&mut state);
        assert_eq!(state.params.len(), ParamId::COUNT);
        assert!(matches!(state.params["osc_a_octave"], ParamValue::I32(2)));
        assert!(matches!(
            state.params["osc_a_own_table"],
            ParamValue::I32(0)
        ));
        let master = ParamId::MASTER.spec().default;
        assert!(matches!(state.params["master"], ParamValue::F32(m) if m == master));
    }

    #[test]
    fn every_parameter_has_a_key_for_saving() {
        assert_eq!(
            SynthParams::new(Default::default()).param_map().len(),
            ParamId::COUNT
        );
    }
}
