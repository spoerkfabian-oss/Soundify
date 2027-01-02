//! Button that shows the MIDI keyboards and switches them off and on.

use std::sync::Arc;

use eframe::egui;
use soundify_model::{MidiSource, ParamAccess, ParamStore, SharedState};
use soundify_services::midi::{MidiDevices, MidiInputs};
use soundify_ui::theme;

/// The MIDI keyboards and their button.
pub struct MidiButton {
    params: Arc<ParamStore>,
    shared: Arc<SharedState>,
    /// None while switched off, so that other programs can use the keyboards.
    inputs: Option<MidiInputs>,
    /// Names of keyboards that are not wanted.
    off: Vec<String>,
}

impl MidiButton {
    /// Starts to listen to all keyboards but those named in `off`.
    pub fn new(
        params: Arc<ParamStore>,
        shared: Arc<SharedState>,
        on: bool,
        off: Vec<String>,
    ) -> Self {
        let mut button = Self {
            params,
            shared,
            inputs: None,
            off,
        };
        button.switch(on);
        button
    }

    /// Whether it listens.
    pub fn is_on(&self) -> bool {
        self.inputs.is_some()
    }

    /// The keyboards of the moment.
    pub fn devices(&self) -> MidiDevices {
        self.inputs
            .as_ref()
            .map(MidiInputs::devices)
            .unwrap_or_default()
    }

    /// Changes which keyboards are not wanted.
    pub fn set_off(&mut self, off: Vec<String>) {
        if let Some(inputs) = &self.inputs {
            inputs.set_off(off.clone());
        }
        self.off = off;
    }

    /// Starts or stops to listen.
    pub fn switch(&mut self, on: bool) {
        if !on {
            self.shared.midi_knobs().wait_for(None);
        }
        self.inputs = on.then(|| {
            let (params, shared) = (self.params.clone(), self.shared.clone());
            MidiInputs::start(self.off.clone(), move || {
                let mut keyboard = MidiSource::new(shared.clone());
                let params = params.clone();
                move |bytes: &[u8]| {
                    if let Some((knob, position)) = keyboard.receive(bytes) {
                        params.change(knob, position);
                    }
                }
            })
        });
    }

    /// Draws the button. True if it was clicked.
    pub fn show(&self, ui: &mut egui::Ui) -> bool {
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
                let off = |name| format!("{name}: switched off in the settings");
                lines.extend(devices.off.into_iter().map(off));
                ("MIDI", color)
            }
        };
        lines.push(
            "Click to switch MIDI on or off. On Windows, often only one program at a time can \
             use a keyboard."
                .to_owned(),
        );
        let button = ui.button(egui::RichText::new(text).color(color));
        button.on_hover_text(lines.join("\n")).clicked()
    }
}
