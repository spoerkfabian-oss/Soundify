//! Offers the parameters of `soundify-model` to the DAW.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use nih_plug::prelude::*;
use nih_plug_egui::EguiState;
use soundify_dsp::Patch;
use soundify_model::{patch, Curve, ParamAccess, ParamId, ParamSpec};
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
            Curve::Linear { .. } | Curve::Power { .. } => Self::Smooth(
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
    /// Place of the parameter whose knob is being dragged, or [`NONE`].
    dragged: AtomicUsize,
}

const NONE: usize = usize::MAX;

impl SynthParams {
    /// All parameters at their defaults.
    pub fn new() -> Self {
        Self {
            list: ParamId::all().map(|id| HostParam::new(id.spec())).collect(),
            window: EguiState::from_size(EDITOR_SIZE.x as u32, EDITOR_SIZE.y as u32),
            dragged: AtomicUsize::new(NONE),
        }
    }

    /// The parameter whose knob movement has begun but not ended. Forgets it.
    pub fn take_dragged(&self) -> Option<ParamPtr> {
        let index = self.dragged.swap(NONE, Ordering::Relaxed);
        self.list.get(index).map(HostParam::pointer)
    }

    /// The current settings for the engine. Real-time safe.
    pub fn patch(&self) -> Patch {
        patch(|id| self.list[id.index()].modulated())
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

    #[test]
    fn the_daw_starts_with_the_same_sound_as_the_app() {
        assert_eq!(SynthParams::new().patch(), patch(|id| id.spec().default));
    }

    #[test]
    fn the_daw_shows_the_same_text_as_the_interface() {
        let params = SynthParams::new();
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
    fn every_parameter_has_a_key_for_saving() {
        assert_eq!(SynthParams::new().param_map().len(), ParamId::COUNT);
    }
}
