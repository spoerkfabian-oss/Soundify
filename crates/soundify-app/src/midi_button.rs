//! Button that shows the MIDI keyboards and switches them off and on.

use std::sync::Arc;

use eframe::egui;
use soundify_model::{MidiSource, SharedState};
use soundify_services::midi::MidiInputs;
use soundify_ui::theme;

/// The MIDI keyboards and their button.
pub struct MidiButton {
    shared: Arc<SharedState>,
    /// None while switched off, so that other programs can use the keyboards.
    inputs: Option<MidiInputs>,
}

impl MidiButton {
    /// Starts to listen to all keyboards.
    pub fn new(shared: Arc<SharedState>) -> Self {
        let mut button = Self {
            shared,
            inputs: None,
        };
        button.switch(true);
        button
    }

    fn switch(&mut self, on: bool) {
        self.inputs = on.then(|| {
            let shared = self.shared.clone();
            MidiInputs::start(move || {
                let mut keyboard = MidiSource::new(shared.clone());
                move |bytes: &[u8]| keyboard.receive(bytes)
            })
        });
    }

    /// Draws the button.
    pub fn show(&mut self, ui: &mut egui::Ui) {
        let devices = self.inputs.as_ref().map(MidiInputs::devices);
        let mut lines = Vec::new();
        let (text, color) = match devices {
            None => {
                lines.push("MIDI keyboards are switched off.".to_owned());
                ("MIDI off", theme::TEXT_DIM)
            }
            Some(devices) => {
                let color = if !devices.open.is_empty() {
                    theme::ACCENT_MAIN
                } else if !devices.refused.is_empty() {
                    theme::WARNING
                } else {
                    lines.push("Connect a MIDI keyboard, and it plays at once.".to_owned());
                    theme::TEXT_DIM
                };
                lines.extend(devices.open);
                let in_use =
                    |name| format!("{name}: cannot be opened, probably used by another program");
                lines.extend(devices.refused.into_iter().map(in_use));
                ("MIDI", color)
            }
        };
        lines.push(
            "Click to switch MIDI on or off. On Windows, often only one program at a time can \
             use a keyboard."
                .to_owned(),
        );
        let button = ui.button(egui::RichText::new(text).color(color));
        if button.on_hover_text(lines.join("\n")).clicked() {
            self.switch(self.inputs.is_none());
        }
    }
}
