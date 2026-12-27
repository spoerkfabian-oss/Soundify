//! Leaves nothing behind when the DAW closes the window in the middle of an action.

use std::any::Any;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

use nih_plug::prelude::*;
use soundify_model::SharedState;

use crate::params::SynthParams;
use crate::size::WindowSize;

/// Passes everything on to the real editor, makes its window as large as chosen and cleans up
/// when it closes.
pub struct TidyEditor {
    editor: Box<dyn Editor>,
    params: Arc<SynthParams>,
    shared: Arc<SharedState>,
    size: Arc<WindowSize>,
    /// Scale of the screen as the DAW told it (`f32` bits).
    screen: AtomicU32,
}

impl TidyEditor {
    /// Wraps `editor`.
    pub fn new(
        editor: Box<dyn Editor>,
        params: Arc<SynthParams>,
        shared: Arc<SharedState>,
        size: Arc<WindowSize>,
    ) -> Self {
        Self {
            editor,
            params,
            shared,
            size,
            screen: AtomicU32::new(1.0_f32.to_bits()),
        }
    }
}

impl Editor for TidyEditor {
    fn spawn(
        &self,
        parent: ParentWindowHandle,
        context: Arc<dyn GuiContext>,
    ) -> Box<dyn Any + Send> {
        // The real editor draws everything larger if it believes in a finer screen. Only the
        // window's size has to follow, see `size`.
        let screen = f32::from_bits(self.screen.load(Ordering::Relaxed));
        let factor = screen * self.size.open();
        // The system scales there, and any factor would break the mouse.
        if cfg!(not(target_os = "macos")) {
            self.editor.set_scale_factor(factor);
        }
        Box::new(OpenWindow {
            window: Some(self.editor.spawn(parent, context.clone())),
            context,
            params: self.params.clone(),
            shared: self.shared.clone(),
            size: self.size.clone(),
        })
    }

    fn size(&self) -> (u32, u32) {
        let (width, height) = self.editor.size();
        let factor = self.size.factor();
        // Never larger than what is drawn, or a line of the window behind it would show.
        let scaled = |points: u32| (points as f32 * factor).floor() as u32;
        (scaled(width), scaled(height))
    }

    fn set_scale_factor(&self, factor: f32) -> bool {
        // Not while the window is open.
        let usable = factor.is_finite() && factor > 0.0;
        let taken = usable && self.editor.set_scale_factor(factor);
        if taken {
            self.screen.store(factor.to_bits(), Ordering::Relaxed);
        }
        taken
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
    size: Arc<WindowSize>,
}

impl Drop for OpenWindow {
    fn drop(&mut self) {
        // First the window, so that it cannot start anything new.
        self.window = None;
        self.size.close();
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
