//! Button that hands the current sound over to Musiton.

use std::path::PathBuf;
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use eframe::egui;
use soundify_model::{ParamStore, SharedState};
use soundify_services::outbox::{musiton_folder, send, SendError};
use soundify_ui::theme;

use crate::bounce::{Snapshot, RATE};

/// How long the answer stays.
const SHOWN: Duration = Duration::from_secs(10);

type Sent = Result<PathBuf, SendError>;

/// The button and what it is doing.
#[derive(Default)]
pub struct SendButton {
    sending: Option<JoinHandle<Sent>>,
    /// What came of it, and since when it is shown.
    answer: Option<(Result<String, String>, Instant)>,
}

impl SendButton {
    /// Draws the button and beside it, for a while, what came of the last click.
    pub fn show(&mut self, ui: &mut egui::Ui, params: &Arc<ParamStore>, shared: &SharedState) {
        if let Some(done) = self.sending.take_if(|s| s.is_finished()) {
            let answer = match done.join() {
                Ok(Ok(path)) => Ok(path.display().to_string()),
                Ok(Err(e)) => Err(e.to_string()),
                Err(_) => Err("the sound could not be rendered".to_owned()),
            };
            self.answer = Some((answer, Instant::now()));
        }
        let text = if self.sending.is_some() {
            "Sending…"
        } else {
            "Send to Musiton"
        };
        let button = ui.add_enabled(self.sending.is_none(), egui::Button::new(text));
        let hint = "Renders this sound for Musiton: the last played key, held for a bar, or one \
                    round of the pattern if the sequencer is on";
        if button.on_hover_text(hint).clicked() {
            self.answer = None;
            let snapshot = Snapshot::new(&**params, shared);
            self.sending = Some(std::thread::spawn(move || {
                soundify_profiling::register_thread("Send to Musiton");
                let folder = musiton_folder()?;
                let sound = {
                    soundify_profiling::zone!("Render sound");
                    snapshot.render()
                };
                soundify_profiling::zone!("Write sound file");
                send(&folder, &sound.name, RATE, sound.samples)
            }));
        }
        self.answer.take_if(|(_, since)| since.elapsed() > SHOWN);
        match &self.answer {
            Some((Ok(path), _)) => {
                ui.weak("Sent: Musiton shows it as soon as it is open")
                    .on_hover_text(path);
            }
            Some((Err(problem), _)) => {
                ui.colored_label(theme::WARNING, "Not sent")
                    .on_hover_text(problem);
            }
            None => {}
        }
    }

    /// Before the app closes: waits until a sound on its way has arrived.
    pub fn finish(&mut self) {
        if let Some(sending) = self.sending.take() {
            if !matches!(sending.join(), Ok(Ok(_))) {
                eprintln!("the sound was not sent to Musiton");
            }
        }
    }

    /// True while an answer needs the room of the window's title.
    pub fn has_answer(&self) -> bool {
        self.answer.is_some()
    }
}
