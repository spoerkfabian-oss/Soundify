//! Menu with the rooms of the convolver.

use std::sync::Arc;

use egui::{vec2, RichText, Ui};
use soundify_dsp::{MAX_ROOM_SECONDS, ROOM_NAMES};
use soundify_files::{choose_recording, Pending, WavError};
use soundify_model::{OwnRoom, SharedState};

use crate::theme;

const WIDTH: f32 = 130.0;

/// The menu and the file that is being read for it.
#[derive(Debug, Default)]
pub struct RoomMenu {
    reading: Option<Pending<Result<OwnRoom, WavError>>>,
    problem: Option<String>,
}

impl RoomMenu {
    /// Takes over a file that has been read. Call in every picture.
    pub fn take_file(&mut self, ui: &Ui, shared: &SharedState) {
        if let Some(reading) = self.reading.take_if(|r| r.is_done()) {
            match reading.finish() {
                Some(Ok(room)) => shared.room().set(Some(Arc::new(room))),
                Some(Err(e)) => self.problem = Some(e.to_string()),
                None => {}
            }
        }
        if self.reading.is_some() {
            ui.ctx().request_repaint();
        }
    }

    /// Draws it as high as a knob, with its name below.
    pub fn show(&mut self, ui: &mut Ui, shared: &SharedState) {
        let small = |text: &str| RichText::new(text).font(theme::small_font());
        let layout = egui::Layout::top_down(egui::Align::Center);
        ui.allocate_ui_with_layout(vec2(WIDTH, 74.0), layout, |ui| {
            ui.set_width(WIDTH);
            ui.add_space(12.0);
            let room = shared.room().get();
            egui::ComboBox::from_id_salt("room")
                .selected_text(small(room.name()))
                .width(WIDTH)
                .truncate()
                .height(400.0)
                .show_ui(ui, |ui| {
                    for (which, name) in ROOM_NAMES.iter().enumerate() {
                        let chosen = *room == OwnRoom::BuiltIn(which);
                        if ui.selectable_label(chosen, *name).clicked() {
                            self.problem = None;
                            shared.room().set(Some(Arc::new(OwnRoom::BuiltIn(which))));
                        }
                    }
                    ui.separator();
                    if ui.selectable_label(false, "Import room…").clicked() {
                        self.import();
                    }
                })
                .response
                .on_hover_text(
                    "The room the sound stands in. Import takes impulse responses \
                     (WAV, AIFF, FLAC, MP3, OGG) up to 6 seconds.",
                );
            let unreadable = shared.room().problem().map(|p| p.to_string());
            match self.problem.clone().or(unreadable) {
                Some(problem) => ui.label(small(&problem).color(theme::WARNING)),
                None => ui.label(small("ROOM").color(theme::TEXT_DIM)),
            };
        });
    }

    fn import(&mut self) {
        if self.reading.is_none() {
            self.problem = None;
            // Silence at the start does not count, so a little more is read.
            self.reading = Some(choose_recording(1.5 * MAX_ROOM_SECONDS, |r| {
                OwnRoom::recorded(&r.name, r.rate, r.frames)
            }));
        }
    }
}
