//! Leaves nothing behind when the DAW closes the window in the middle of an action.

use std::any::Any;
use std::sync::Arc;

use nih_plug::prelude::*;
use soundify_model::SharedState;

use crate::params::SynthParams;

/// Passes everything on to the real editor, and cleans up when its window closes.
pub struct TidyEditor {
    editor: Box<dyn Editor>,
    params: Arc<SynthParams>,
    shared: Arc<SharedState>,
}

impl TidyEditor {
    /// Wraps `editor`.
    pub fn new(
        editor: Box<dyn Editor>,
        params: Arc<SynthParams>,
        shared: Arc<SharedState>,
    ) -> Self {
        Self {
            editor,
            params,
            shared,
        }
    }
}

impl Editor for TidyEditor {
    fn spawn(
        &self,
        parent: ParentWindowHandle,
        context: Arc<dyn GuiContext>,
    ) -> Box<dyn Any + Send> {
        Box::new(OpenWindow {
            window: Some(self.editor.spawn(parent, context.clone())),
            context,
            params: self.params.clone(),
            shared: self.shared.clone(),
        })
    }

    fn size(&self) -> (u32, u32) {
        self.editor.size()
    }

    fn set_scale_factor(&self, factor: f32) -> bool {
        self.editor.set_scale_factor(factor)
    }

    fn param_value_changed(&self, id: &str, normalized_value: f32) {
        self.editor.param_value_changed(id, normalized_value);
    }

    fn param_modulation_changed(&self, id: &str, modulation_offset: f32) {
        self.editor.param_modulation_changed(id, modulation_offset);
    }

    fn param_values_changed(&self) {
        self.editor.param_values_changed();
    }
}

/// An open window; the DAW drops it to close it.
struct OpenWindow {
    /// The real window. Only empty while closing.
    window: Option<Box<dyn Any + Send>>,
    context: Arc<dyn GuiContext>,
    params: Arc<SynthParams>,
    shared: Arc<SharedState>,
}

impl Drop for OpenWindow {
    fn drop(&mut self) {
        // First the window, so that it cannot start anything new.
        self.window = None;
        self.shared.release_keys();
        if let Some(dragged) = self.params.take_dragged() {
            // Without this the DAW would believe the knob is still held and ignore its
            // automation.
            // SAFETY: the pointer leads into `self.params`, which is alive.
            #[allow(unsafe_code)]
            unsafe {
                self.context.raw_end_set_parameter(dragged);
            }
        }
    }
}
