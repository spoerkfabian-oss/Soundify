//! Button that shows the connected MIDI keyboards and switches them off and on.

use std::sync::Arc;

use eframe::egui;
use soundify_model::SharedState;
use soundify_services::midi::{MidiKeyboards, MidiReceiver};

/// Passes the keyboards on to the audio thread.
struct ToSharedState(Arc<SharedState>);

impl MidiReceiver for ToSharedState {
    fn message(&self, bytes: &[u8]) {
        self.0.midi().receive(bytes);
    }

    fn disconnected(&self) {
        self.0.midi().release_all();
    }
}

/// The MIDI keyboards and their button.
pub struct MidiButton {
    shared: Arc<SharedState>,
    /// None while switched off.
    keyboards: Option<MidiKeyboards>,
}

impl MidiButton {
    /// Starts to listen to all keyboards.
    pub fn new(shared: Arc<SharedState>) -> Self {
        let mut button = Self {
            shared,
            keyboards: None,
        };
        button.switch(true);
        button
    }

    fn switch(&mut self, on: bool) {
        self.keyboards = on.then(|| {
            let receiver = ToSharedState(self.shared.clone());
            MidiKeyboards::listen(Arc::new(receiver))
        });
    }

    /// Draws the button.
    pub fn show(&mut self, ui: &mut egui::Ui) {
        let names = self.keyboards.as_ref().map(MidiKeyboards::names);
        let (text, hint) = match &names {
            None => (
                "MIDI off".to_owned(),
                "No MIDI keyboard is used.".to_owned(),
            ),
            Some(names) if names.is_empty() => (
                "MIDI: none".to_owned(),
                "Connect a MIDI keyboard, and it plays at once.".to_owned(),
            ),
            Some(names) => (format!("MIDI: {}", names.len()), names.join("\n")),
        };
        let on = names.is_some();
        let hint = format!(
            "{hint}\nClick to switch MIDI on or off. On Windows, only one program at a time can use a keyboard."
        );
        if ui.selectable_label(on, text).on_hover_text(hint).clicked() {
            self.switch(!on);
        }
    }
}
