//! The clip sequencer: twelve patterns of notes and how they are played.

use std::sync::Arc;

use egui::{vec2, Color32, RichText, Ui};
use soundify_dsp::{Clip, ClipNote, CLIP_COUNT, MAX_CLIP_BEATS, MAX_CLIP_NOTES};
use soundify_files::{choose_midi, MidiError, MidiNote, MidiTrack, Pending};
use soundify_model::{ParamId, SharedState};

use crate::clip_ideas::{from_midi, idea, BAR, IDEAS};
use crate::editor::{section, switch, title};
use crate::knob::knob;
use crate::mixer::toggle;
use crate::piano_roll::{Lane, PianoRoll, HELP};
use crate::sources::Sound;
use crate::theme;

/// Steps back that are kept.
const MAX_UNDO: usize = 100;
const GRIDS: [(&str, f32); 9] = [
    ("1/1", 4.0),
    ("1/2", 2.0),
    ("1/4", 1.0),
    ("1/8", 0.5),
    ("1/8 T", 1.0 / 3.0),
    ("1/16", 0.25),
    ("1/16 T", 1.0 / 6.0),
    ("1/32", 0.125),
    ("1/64", 0.0625),
];
const LENGTHS: [usize; 12] = [1, 2, 3, 4, 6, 8, 12, 16, 24, 32, 48, 64];

/// The page and what it remembers.
#[derive(Debug, Default)]
pub struct ClipPanel {
    roll: PianoRoll,
    /// The pattern that is shown, once one was.
    shown: Option<usize>,
    /// Patterns as they were before a change, and after changes that were taken back.
    past: Vec<(usize, Arc<Clip>)>,
    future: Vec<(usize, Arc<Clip>)>,
    copied: Option<Arc<Clip>>,
    reading: Option<Pending<Result<Vec<MidiTrack>, MidiError>>>,
    /// Tracks of a file, of which the user chooses one.
    tracks: Vec<MidiTrack>,
    message: Option<String>,
    /// The sound that the steps back belong to, see `ClipStore::loads`.
    loads: usize,
}

fn small(text: &str) -> RichText {
    RichText::new(text).font(theme::small_font())
}

impl ClipPanel {
    /// Draws the page with a fixed height.
    pub fn show(&mut self, ui: &mut Ui, sound: &Sound, height: f32) {
        let (params, shared) = (sound.params, sound.shared);
        let p = ParamId::sequencer();
        let pattern = p.pattern.spec().curve.value(params.get(p.pattern)) as usize;
        let which = pattern.clamp(1, CLIP_COUNT) - 1;
        self.take_file(ui, shared, which);
        let loads = shared.clips().loads();
        if std::mem::replace(&mut self.loads, loads) != loads {
            // Steps back would bring patterns of the sound before.
            self.past.clear();
            self.future.clear();
            self.message = None;
            self.shown = None;
        }
        if self.shown.replace(which) != Some(which) {
            self.roll.look_at(&shared.clips().get(which));
        }
        let accent = if params.get(p.enabled) >= 0.5 {
            theme::ACCENT_CLIP
        } else {
            theme::TEXT_DIM
        };
        section(ui, |ui| {
            ui.set_height(height - 20.0);
            ui.horizontal(|ui| {
                switch(ui, params, p.enabled);
                title(ui, "SEQUENCER", accent);
                ui.add_space(8.0);
                start(ui, sound);
                ui.add_space(8.0);
                for id in [p.speed, p.transpose, p.swing] {
                    knob(ui, sound, id, accent);
                }
                ui.add_space(8.0);
                ui.vertical(|ui| {
                    ui.add_space(8.0);
                    let color = theme::ACCENT_CLIP;
                    let hint = "The pattern begins again at its end";
                    toggle(ui, params, p.looping, "LOOP", hint, color);
                    let hint = "The pattern goes on after you release the key";
                    toggle(ui, params, p.hold, "HOLD", hint, color);
                });
                ui.add_space(8.0);
                patterns(ui, sound, which);
            });
            ui.spacing_mut().item_spacing.y = 6.0;
            ui.horizontal(|ui| {
                ui.set_height(22.0);
                ui.spacing_mut().item_spacing.x = 5.0;
                if self.tracks.is_empty() {
                    self.tools(ui, shared, which);
                } else {
                    self.choose_track(ui, shared, which);
                }
            });
            // The first picture of a window can be smaller than it.
            let size = vec2(
                ui.available_width().max(100.0),
                ui.available_height().max(100.0),
            );
            let clip = shared.clips().get(which);
            let plays = shared.clip_place().filter(|_| params.get(p.enabled) >= 0.5);
            if let Some(edit) = self.roll.show(ui, &clip, plays, size) {
                if edit.begins {
                    self.remember(which, clip);
                }
                shared.clips().set(which, edit.clip);
            }
        });
    }

    /// Keeps a pattern so that a change can be taken back.
    fn remember(&mut self, which: usize, clip: Arc<Clip>) {
        self.future.clear();
        // A movement that changed nothing left the same behind.
        if self
            .past
            .last()
            .is_some_and(|l| l.0 == which && l.1 == clip)
        {
            return;
        }
        if self.past.len() == MAX_UNDO {
            self.past.remove(0);
        }
        self.past.push((which, clip));
    }

    /// Exchanges the whole pattern.
    fn replace(&mut self, shared: &SharedState, which: usize, clip: Arc<Clip>) {
        self.message = None;
        self.remember(which, shared.clips().get(which));
        self.roll.look_at(&clip);
        shared.clips().set(which, clip);
    }

    /// Takes the last change back, or does it again.
    fn step(&mut self, sound: &SharedState, back: bool) -> Option<usize> {
        let clips = sound.clips();
        let (from, to) = if back {
            (&mut self.past, &mut self.future)
        } else {
            (&mut self.future, &mut self.past)
        };
        // What is already there is no step.
        while let Some((which, clip)) = from.pop() {
            let now = clips.get(which);
            if now != clip {
                to.push((which, now));
                clips.set(which, clip);
                return Some(which);
            }
        }
        None
    }

    fn tools(&mut self, ui: &mut Ui, shared: &SharedState, which: usize) {
        let clip = shared.clips().get(which);
        ui.menu_button(small("IDEAS"), |ui| {
            for (name, bars, steps) in IDEAS {
                if ui.button(name).clicked() {
                    self.replace(shared, which, Arc::new(idea(bars, steps)));
                    ui.close_menu();
                }
            }
        })
        .response
        .on_hover_text("Patterns to begin with. They replace this one; UNDO brings it back.");
        let import = ui.button(small("IMPORT MIDI…"));
        if import
            .on_hover_text("Notes of a MIDI file, up to 16 bars")
            .clicked()
            && self.reading.is_none()
        {
            self.message = None;
            self.reading = Some(choose_midi());
        }
        ui.separator();
        ui.label(small("GRID").color(theme::TEXT_DIM));
        let grid = GRIDS.iter().find(|g| g.1 == self.roll.grid);
        egui::ComboBox::from_id_salt("clip grid")
            .selected_text(small(grid.map_or("", |g| g.0)))
            .width(62.0)
            .height(300.0)
            .show_ui(ui, |ui| {
                for (name, beats) in GRIDS {
                    ui.selectable_value(&mut self.roll.grid, beats, name);
                }
            });
        ui.label(small("LENGTH").color(theme::TEXT_DIM));
        egui::ComboBox::from_id_salt("clip length")
            .selected_text(small(&length_name(clip.beats())))
            .width(76.0)
            .height(340.0)
            .show_ui(ui, |ui| {
                for beats in LENGTHS {
                    let label = ui.selectable_label(beats == clip.beats(), length_name(beats));
                    if label.clicked() && beats != clip.beats() {
                        let new = Clip::new(clip.notes().to_vec(), beats);
                        self.replace(shared, which, Arc::new(new));
                    }
                }
            })
            .response
            .on_hover_text(
                "Shorter patterns lose the notes behind their end; UNDO brings them back",
            );
        let fits = 2 * clip.beats() <= MAX_CLIP_BEATS && 2 * clip.notes().len() <= MAX_CLIP_NOTES;
        let double = ui.add_enabled(fits, egui::Button::new(small("DOUBLE")));
        let hint = "Twice as long, with the same notes again";
        if double.on_hover_text(hint).clicked() {
            self.replace(shared, which, Arc::new(doubled(&clip)));
        }
        ui.separator();
        for (lane, name, hint) in [
            (Lane::Velocity, "VELOCITY", "How hard the notes are played"),
            (
                Lane::Chance,
                "CHANCE",
                "How often the notes play: at half height every second time",
            ),
        ] {
            let label = ui.selectable_label(self.roll.lane == lane, small(name));
            if label.on_hover_text(hint).clicked() {
                self.roll.lane = lane;
            }
        }
        ui.separator();
        if ui
            .button(small("COPY"))
            .on_hover_text("Copies the whole pattern")
            .clicked()
        {
            self.copied = Some(clip.clone());
        }
        let paste = ui.add_enabled(self.copied.is_some(), egui::Button::new(small("PASTE")));
        if paste
            .on_hover_text("Replaces this pattern by the copied one")
            .clicked()
        {
            if let Some(copied) = self.copied.clone() {
                self.replace(shared, which, copied);
            }
        }
        if ui
            .button(small("DELETE"))
            .on_hover_text("Deletes the chosen notes, or all")
            .clicked()
        {
            let rest = self.roll.without_chosen(&clip);
            let new = rest.unwrap_or_else(|| Clip::new(Vec::new(), clip.beats()));
            self.remember(which, clip);
            shared.clips().set(which, Arc::new(new));
        }
        for (name, back) in [("UNDO", true), ("REDO", false)] {
            let steps = if back { &self.past } else { &self.future };
            let button = ui.add_enabled(!steps.is_empty(), egui::Button::new(small(name)));
            if button.clicked() {
                if let Some(changed) = self.step(shared, back) {
                    self.message =
                        (changed != which).then(|| format!("That was in pattern {}", changed + 1));
                }
            }
        }
        let help = ui.label(small("MOUSE ?").color(theme::TEXT_DIM));
        help.on_hover_text(HELP);
        let unreadable = shared.clips().problem().map(|p| p.to_string());
        if let Some(message) = &self.message.clone().or(unreadable) {
            let label = egui::Label::new(small(message).color(theme::WARNING)).truncate();
            ui.add(label).on_hover_text(message);
        }
    }

    /// Takes over a file that has been read.
    fn take_file(&mut self, ui: &Ui, shared: &SharedState, which: usize) {
        if let Some(reading) = self.reading.take_if(|r| r.is_done()) {
            match reading.finish() {
                Some(Ok(tracks)) => match &tracks[..] {
                    [one] => self.import(shared, which, &one.notes),
                    _ => self.tracks = tracks,
                },
                Some(Err(e)) => self.message = Some(e.to_string()),
                None => {}
            }
        }
        if self.reading.is_some() {
            ui.ctx().request_repaint();
        }
    }

    fn import(&mut self, shared: &SharedState, which: usize, notes: &[MidiNote]) {
        let (clip, whole) = from_midi(notes);
        self.replace(shared, which, Arc::new(clip));
        if !whole {
            let bars = MAX_CLIP_BEATS / BAR;
            let text =
                format!("Not everything fitted: at most {bars} bars, {MAX_CLIP_NOTES} notes");
            self.message = Some(text);
        }
    }

    /// Instead of the tools, while a file with several tracks waits.
    fn choose_track(&mut self, ui: &mut Ui, shared: &SharedState, which: usize) {
        ui.label(small("The file has several tracks. Take").color(theme::TEXT));
        let mut chosen = None;
        ui.menu_button(small("CHOOSE A TRACK"), |ui| {
            egui::ScrollArea::vertical()
                .max_height(320.0)
                .show(ui, |ui| {
                    for (i, track) in self.tracks.iter().enumerate() {
                        let text = format!("{} ({} notes)", track.name, track.notes.len());
                        if ui.button(text).clicked() {
                            chosen = Some(i..i + 1);
                            ui.close_menu();
                        }
                    }
                });
        });
        if ui.button(small("ALL TOGETHER")).clicked() {
            chosen = Some(0..self.tracks.len());
        }
        if ui.button(small("CANCEL")).clicked() {
            self.tracks.clear();
        }
        if let Some(chosen) = chosen {
            let notes = self.tracks[chosen].iter().flat_map(|t| &t.notes);
            let notes: Vec<MidiNote> = notes.copied().collect();
            self.tracks.clear();
            self.import(shared, which, &notes);
        }
    }
}

fn length_name(beats: usize) -> String {
    match (beats / BAR, beats % BAR) {
        (1, 0) => "1 bar".into(),
        (bars, 0) => format!("{bars} bars"),
        (0, 1) => "1 beat".into(),
        _ => format!("{beats} beats"),
    }
}

fn doubled(clip: &Clip) -> Clip {
    let later = clip.notes().iter().map(|n| ClipNote {
        start: n.start + clip.beats() as f32,
        ..*n
    });
    let notes = clip.notes().iter().copied().chain(later);
    Clip::new(notes.collect(), 2 * clip.beats())
}

/// What starts the pattern, and the button that does.
fn start(ui: &mut Ui, sound: &Sound) {
    let (params, shared, id) = (sound.params, sound.shared, ParamId::sequencer().start);
    let by_itself = params.get(id) >= 0.5;
    ui.vertical(|ui| {
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 3.0;
            for (value, name, hint) in [
                (
                    0.0,
                    "KEY",
                    "A key starts the pattern in its pitch; C4 plays it as drawn",
                ),
                (
                    1.0,
                    "SONG",
                    "The pattern runs with the song of the DAW, or with PLAY. \
                     Keys play their own notes besides.",
                ),
            ] {
                let label = ui.selectable_label(by_itself == (value > 0.5), small(name));
                if label.on_hover_text(hint).clicked() {
                    params.change(id, value);
                }
            }
        });
        let runs = shared.clip_runs();
        let (text, fill, ink) = if runs && by_itself {
            ("■ STOP", theme::ACCENT_CLIP, theme::BACKGROUND)
        } else {
            ("▶ PLAY", theme::WELL, theme::TEXT)
        };
        let button = play_button(text, fill, ink);
        let hint = "Runs the pattern without a song";
        if ui.add(button).on_hover_text(hint).clicked() {
            let runs = !(runs && by_itself);
            shared.set_clip_runs(runs);
            if runs {
                // Whoever presses PLAY wants to hear it, whatever is chosen above.
                for id in [id, ParamId::sequencer().enabled] {
                    if params.get(id) < 0.5 {
                        params.change(id, 1.0);
                    }
                }
            }
        }
    });
}

fn play_button(text: &str, fill: Color32, ink: Color32) -> egui::Button<'static> {
    let size = vec2(76.0, 24.0);
    egui::Button::new(small(text).color(ink))
        .fill(fill)
        .min_size(size)
}

/// The buttons that choose a pattern; those with notes are bright.
fn patterns(ui: &mut Ui, sound: &Sound, which: usize) {
    let id = ParamId::sequencer().pattern;
    ui.vertical(|ui| {
        ui.add_space(8.0);
        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
        for row in 0..2 {
            ui.horizontal(|ui| {
                for i in row * CLIP_COUNT / 2..(row + 1) * CLIP_COUNT / 2 {
                    let (fill, ink) = match (i == which, sound.shared.clips().has_notes(i)) {
                        (true, _) => (theme::ACCENT_CLIP, theme::BACKGROUND),
                        (_, true) => (theme::faded(theme::ACCENT_CLIP, 0.3), theme::TEXT),
                        _ => (theme::WELL, theme::TEXT_DIM),
                    };
                    let text = small(&(i + 1).to_string()).color(ink);
                    let button = egui::Button::new(text)
                        .fill(fill)
                        .min_size(vec2(34.0, 24.0));
                    if ui
                        .add(button)
                        .on_hover_text("Shows and plays this pattern")
                        .clicked()
                    {
                        let position = id.spec().curve.position((i + 1) as f32);
                        sound.params.change(id, position);
                    }
                }
            });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changes_can_be_taken_back_and_done_again() {
        let shared = SharedState::default();
        let mut panel = ClipPanel::default();
        let clip = |beats| Arc::new(Clip::new(Vec::new(), beats));
        panel.replace(&shared, 0, clip(8));
        panel.replace(&shared, 3, clip(16));
        assert_eq!(panel.step(&shared, true), Some(3));
        assert_eq!(shared.clips().get(3), clip(4));
        assert_eq!(panel.step(&shared, true), Some(0));
        assert_eq!(panel.step(&shared, true), None);
        assert_eq!(panel.step(&shared, false), Some(0));
        assert_eq!(shared.clips().get(0), clip(8));
        panel.replace(&shared, 0, clip(1));
        assert_eq!(panel.step(&shared, false), None, "a new change ends that");
    }

    #[test]
    fn doubling_repeats_the_notes() {
        let (_, bars, steps) = IDEAS[0];
        let clip = idea(bars, steps);
        let twice = doubled(&clip);
        assert_eq!(twice.beats(), 8);
        assert_eq!(twice.notes().len(), 2 * clip.notes().len());
        assert_eq!(twice.notes()[clip.notes().len()].start, 4.0);
    }
}
