//! The notes of a pattern, drawn and moved with the mouse.

use std::sync::Arc;

use egui::{pos2, vec2, Align2, Key, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Ui, Vec2};
use soundify_dsp::{Clip, ClipNote, MAX_CLIP_NOTES, MIN_NOTE_BEATS};

use crate::theme;

const KEYS_WIDTH: f32 = 34.0;
const LANE_HEIGHT: f32 = 44.0;
const ROW: f32 = 10.0;
/// How close to its end a note is made longer instead of moved.
const EDGE: f32 = 6.0;
/// Shortest part of a pattern that fills the width.
const CLOSEST: f32 = 1.0;

/// How the mouse works here.
pub const HELP: &str = "Click: new note, pull it longer\n\
     Drag a note to move it, its right end to change its length\n\
     Right click: delete\n\
     Shift + drag: choose several, to move or delete them together\n\
     Alt: without the grid\n\
     Wheel: up and down.  Shift + wheel: along.  Ctrl + wheel: closer\n\
     Below the notes: paint velocity or chance";

/// Names a note, however the list is sorted.
type Name = (u32, u8);

fn name(n: &ClipNote) -> Name {
    (n.start.to_bits(), n.note)
}

/// What the lane below the notes shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Lane {
    #[default]
    Velocity,
    Chance,
}

impl Lane {
    fn get(self, n: &ClipNote) -> f32 {
        match self {
            Self::Velocity => n.velocity,
            Self::Chance => n.chance,
        }
    }

    fn set(self, n: &mut ClipNote, value: f32) {
        match self {
            // At 0 a note would be lost from sight.
            Self::Velocity => n.velocity = value.max(0.01),
            Self::Chance => n.chance = value,
        }
    }
}

/// What the mouse does. `from` is where it began, `clip` and `chosen` are as they were then.
#[derive(Debug)]
enum Drag {
    Move {
        from: Place,
        clip: Arc<Clip>,
        chosen: Vec<Name>,
    },
    Resize {
        from: Place,
        clip: Arc<Clip>,
        chosen: Vec<Name>,
    },
    Select {
        from: Pos2,
    },
    Lane {
        x: f32,
    },
}

/// A place in the pattern.
#[derive(Debug, Clone, Copy)]
struct Place {
    beat: f32,
    note: i32,
}

/// Remembers the visible part, the chosen notes and what is being dragged.
#[derive(Debug)]
pub struct PianoRoll {
    /// Grid in quarter notes.
    pub grid: f32,
    /// What is shown below the notes.
    pub lane: Lane,
    chosen: Vec<Name>,
    drag: Option<Drag>,
    /// First visible quarter note and how many are visible.
    first: f32,
    visible: f32,
    /// The note at the upper edge.
    top: f32,
}

impl Default for PianoRoll {
    fn default() -> Self {
        Self {
            grid: 0.25,
            lane: Lane::default(),
            chosen: Vec::new(),
            drag: None,
            first: 0.0,
            visible: 4.0,
            top: 72.0,
        }
    }
}

/// A change the user made.
#[derive(Debug)]
pub struct Edit {
    pub clip: Arc<Clip>,
    /// The first change of a movement: the pattern before it is worth remembering.
    pub begins: bool,
}

/// Where things are on the screen.
#[derive(Clone, Copy)]
struct Area {
    notes: Rect,
    lane: Rect,
    first: f32,
    per_beat: f32,
    top: f32,
}

impl Area {
    fn x(&self, beat: f32) -> f32 {
        self.notes.left() + (beat - self.first) * self.per_beat
    }

    fn y(&self, note: f32) -> f32 {
        self.notes.top() + (self.top - note) * ROW
    }

    fn place(&self, p: Pos2) -> Place {
        Place {
            beat: self.first + (p.x - self.notes.left()) / self.per_beat,
            note: (self.top - (p.y - self.notes.top()) / ROW).ceil() as i32,
        }
    }

    fn rect(&self, n: &ClipNote) -> Rect {
        let top = self.y(f32::from(n.note));
        let left = self.x(n.start);
        let right = (left + n.length * self.per_beat).max(left + 3.0);
        Rect::from_min_max(pos2(left, top), pos2(right, top + ROW))
    }
}

impl PianoRoll {
    /// Shows all of a pattern that was not on the screen before.
    pub fn look_at(&mut self, clip: &Clip) {
        self.chosen.clear();
        self.drag = None;
        self.first = 0.0;
        self.visible = clip.beats() as f32;
        let notes = || clip.notes().iter().map(|n| f32::from(n.note));
        let (low, high) = (notes().fold(127.0, f32::min), notes().fold(0.0, f32::max));
        let middle = if low <= high {
            (low + high) / 2.0
        } else {
            62.0
        };
        // `show` keeps it in range.
        self.top = middle.round() + 8.0;
    }

    /// The pattern without the chosen notes, if there are any.
    pub fn without_chosen(&mut self, clip: &Clip) -> Option<Clip> {
        let is_chosen = |n: &ClipNote| self.chosen.contains(&name(n));
        if !clip.notes().iter().any(is_chosen) {
            return None;
        }
        let rest = clip.notes().iter().copied().filter(|n| !is_chosen(n));
        let clip = Clip::new(rest.collect(), clip.beats());
        self.chosen.clear();
        Some(clip)
    }

    /// Draws the notes and the lane below. `place` is where the pattern plays. Returns what the
    /// user changed.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        clip: &Arc<Clip>,
        place: Option<f32>,
        size: Vec2,
    ) -> Option<Edit> {
        let (rect, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
        let split = rect.bottom() - LANE_HEIGHT;
        let left = rect.left() + KEYS_WIDTH;
        let notes = Rect::from_min_max(pos2(left, rect.top()), pos2(rect.right(), split - 3.0));
        let lane = Rect::from_min_max(pos2(left, split), rect.max);
        self.move_view(ui, &response, clip, notes);
        let area = Area {
            notes,
            lane,
            first: self.first,
            per_beat: notes.width().max(1.0) / self.visible,
            top: self.top,
        };
        let edit = self.take_mouse(ui, &response, clip, &area);
        let shown = edit.as_ref().map_or(clip, |e| &e.clip);
        self.paint(ui, &response, shown, place, rect, &area);
        edit
    }

    fn move_view(&mut self, ui: &Ui, response: &Response, clip: &Clip, notes: Rect) {
        let beats = clip.beats() as f32;
        if response.hovered() && self.drag.is_none() {
            let (scroll, zoom) = ui.input(|i| (i.smooth_scroll_delta, i.zoom_delta()));
            let per_beat = notes.width().max(1.0) / self.visible;
            self.top += scroll.y / ROW;
            self.first -= scroll.x / per_beat;
            if let Some(mouse) = response.hover_pos().filter(|_| zoom != 1.0) {
                // What is under the mouse stays there.
                let part = ((mouse.x - notes.left()) / notes.width().max(1.0)).clamp(0.0, 1.0);
                let before = self.visible;
                self.visible = (self.visible / zoom).clamp(CLOSEST, beats);
                self.first += part * (before - self.visible);
            }
        }
        self.visible = self.visible.clamp(CLOSEST.min(beats), beats);
        self.first = self.first.clamp(0.0, beats - self.visible);
        let rows = notes.height() / ROW;
        self.top = self.top.clamp((rows - 1.0).min(127.0), 127.0);
    }

    /// `beat` on the grid at or before it.
    fn on_grid(&self, beat: f32) -> f32 {
        (beat / self.grid + 1.0e-3).floor() * self.grid
    }

    /// The nearest distance that keeps notes on the grid; Alt leaves it free.
    fn distance(&self, ui: &Ui, beats: f32) -> f32 {
        if ui.input(|i| i.modifiers.alt) {
            beats
        } else {
            (beats / self.grid).round() * self.grid
        }
    }

    fn take_mouse(
        &mut self,
        ui: &Ui,
        response: &Response,
        clip: &Arc<Clip>,
        area: &Area,
    ) -> Option<Edit> {
        let (pressed, down, shift, alt) = ui.input(|i| {
            let (p, m) = (&i.pointer, i.modifiers);
            (p.primary_pressed(), p.primary_down(), m.shift, m.alt)
        });
        if !down {
            self.drag = None;
        }
        if response.hovered() && ui.input(|i| i.key_pressed(Key::Delete)) {
            let clip = Arc::new(self.without_chosen(clip)?);
            return Some(Edit { clip, begins: true });
        }
        let mouse = response.interact_pointer_pos()?;
        // The one drawn last lies on top.
        let hit = clip.notes().iter().rev();
        let hit = hit
            .copied()
            .find(|n| area.notes.contains(mouse) && area.rect(n).contains(mouse));
        if response.secondary_clicked() {
            let hit = hit?;
            if !self.chosen.contains(&name(&hit)) {
                self.chosen = vec![name(&hit)];
            }
            let clip = Arc::new(self.without_chosen(clip)?);
            return Some(Edit { clip, begins: true });
        }
        // A quick click can go down and up between two pictures.
        if pressed && (response.is_pointer_button_down_on() || response.clicked()) {
            return self.press(clip, area, mouse, hit, shift, alt);
        }
        match self.drag.take()? {
            Drag::Move {
                from,
                clip: before,
                chosen,
            } => {
                let to = area.place(mouse);
                let beats = self.distance(ui, to.beat - from.beat);
                let semitones = to.note - from.note;
                let edit = self.moved(clip, &before, &chosen, beats, semitones);
                self.drag = Some(Drag::Move {
                    from,
                    clip: before,
                    chosen,
                });
                edit
            }
            Drag::Resize {
                from,
                clip: before,
                chosen,
            } => {
                let beats = self.distance(ui, area.place(mouse).beat - from.beat);
                let shortest = if alt { MIN_NOTE_BEATS } else { self.grid };
                let edit = change(clip, &before, &chosen, |n| {
                    if beats != 0.0 {
                        n.length = (n.length + beats).max(shortest.min(n.length));
                    }
                });
                self.drag = Some(Drag::Resize {
                    from,
                    clip: before,
                    chosen,
                });
                edit
            }
            Drag::Select { from } => {
                let frame = Rect::from_two_pos(from, mouse);
                let inside = clip
                    .notes()
                    .iter()
                    .filter(|n| frame.intersects(area.rect(n)));
                self.chosen = inside.map(name).collect();
                self.drag = Some(Drag::Select { from });
                None
            }
            Drag::Lane { x } => {
                self.drag = Some(Drag::Lane { x: mouse.x });
                self.paint_lane(clip, area, x, mouse)
            }
        }
    }

    /// The mouse button goes down.
    fn press(
        &mut self,
        clip: &Arc<Clip>,
        area: &Area,
        mouse: Pos2,
        hit: Option<ClipNote>,
        shift: bool,
        alt: bool,
    ) -> Option<Edit> {
        let from = area.place(mouse);
        if area.lane.contains(mouse) {
            self.drag = Some(Drag::Lane { x: mouse.x });
            let mut edit = self.paint_lane(clip, area, mouse.x, mouse);
            // Also without a change yet: the movement may bring one.
            let clip = clip.clone();
            edit.get_or_insert(Edit { clip, begins: true }).begins = true;
            return edit;
        }
        if !area.notes.contains(mouse) {
            return None;
        }
        if let Some(hit) = hit {
            let known = self.chosen.iter().position(|c| *c == name(&hit));
            match known {
                Some(place) if shift => {
                    self.chosen.remove(place);
                    return None;
                }
                None if shift => self.chosen.push(name(&hit)),
                None => self.chosen = vec![name(&hit)],
                Some(_) => {}
            }
            let rect = area.rect(&hit);
            let (before, chosen) = (clip.clone(), self.chosen.clone());
            let edge = EDGE.min(rect.width() / 3.0);
            self.drag = Some(if mouse.x > rect.right() - edge {
                Drag::Resize {
                    from,
                    clip: before,
                    chosen,
                }
            } else {
                Drag::Move {
                    from,
                    clip: before,
                    chosen,
                }
            });
            let clip = clip.clone();
            return Some(Edit { clip, begins: true });
        }
        if shift {
            self.chosen.clear();
            self.drag = Some(Drag::Select { from: mouse });
            return None;
        }
        self.chosen.clear();
        if clip.notes().len() >= MAX_CLIP_NOTES {
            return None;
        }
        let start = if alt {
            from.beat
        } else {
            self.on_grid(from.beat)
        };
        let new = ClipNote {
            start: start.max(0.0),
            length: self.grid,
            note: from.note.clamp(0, 127) as u8,
            velocity: 0.8,
            chance: 1.0,
        };
        let notes = clip.notes().iter().copied().chain([new]);
        let clip = Arc::new(Clip::new(notes.collect(), clip.beats()));
        self.chosen = vec![name(&new)];
        self.drag = Some(Drag::Resize {
            from: Place {
                beat: new.start + new.length / 2.0,
                ..from
            },
            clip: clip.clone(),
            chosen: self.chosen.clone(),
        });
        Some(Edit { clip, begins: true })
    }

    /// Moves the chosen notes together, as far as all of them stay in the pattern.
    fn moved(
        &mut self,
        now: &Arc<Clip>,
        before: &Clip,
        chosen: &[Name],
        beats: f32,
        semitones: i32,
    ) -> Option<Edit> {
        let notes = || before.notes().iter().filter(|n| chosen.contains(&name(n)));
        let first = notes().map(|n| n.start).fold(f32::INFINITY, f32::min);
        let last = notes().map(|n| n.start).fold(0.0, f32::max);
        let low = notes().map(|n| i32::from(n.note)).min()?;
        let high = notes().map(|n| i32::from(n.note)).max()?;
        let latest = before.beats() as f32 - MIN_NOTE_BEATS - last;
        let beats = beats.min(latest).max(-first);
        let semitones = semitones.clamp(-low, 127 - high);
        let shift = |n: &mut ClipNote| {
            n.start = (n.start + beats).max(0.0);
            n.note = (i32::from(n.note) + semitones).clamp(0, 127) as u8;
        };
        self.chosen = notes()
            .map(|n| {
                let mut n = *n;
                shift(&mut n);
                name(&n)
            })
            .collect();
        change(now, before, chosen, shift)
    }

    /// Sets velocity or chance of the notes that begin between `x` and the mouse.
    fn paint_lane(&self, clip: &Arc<Clip>, area: &Area, x: f32, mouse: Pos2) -> Option<Edit> {
        let value =
            ((area.lane.bottom() - 2.0 - mouse.y) / (area.lane.height() - 4.0)).clamp(0.0, 1.0);
        let (left, right) = (x.min(mouse.x) - 4.0, x.max(mouse.x) + 4.0);
        let near = |n: &&ClipNote| (left..=right).contains(&(area.x(n.start) + 1.0));
        let near: Vec<Name> = clip.notes().iter().filter(near).map(name).collect();
        // Of a chord, only the chosen notes if there are any.
        let chosen: Vec<Name> = near
            .iter()
            .copied()
            .filter(|n| self.chosen.contains(n))
            .collect();
        let names = if chosen.is_empty() { near } else { chosen };
        change(clip, clip, &names, |n| self.lane.set(n, value))
    }

    fn paint(
        &self,
        ui: &Ui,
        response: &Response,
        clip: &Clip,
        place: Option<f32>,
        whole: Rect,
        area: &Area,
    ) {
        let painter = ui.painter().with_clip_rect(whole);
        painter.rect_filled(whole, 4.0, theme::WELL);
        let (notes, lane) = (area.notes, area.lane);
        let rows = painter.with_clip_rect(Rect::from_min_max(whole.min, notes.max));
        let lowest = (area.top - notes.height() / ROW).floor().max(0.0) as i32;
        for note in lowest..=(area.top.ceil() as i32).min(127) {
            let y = area.y(note as f32);
            let black = matches!(note % 12, 1 | 3 | 6 | 8 | 10);
            let key = Rect::from_min_size(pos2(whole.left(), y), vec2(KEYS_WIDTH - 2.0, ROW));
            let row = Rect::from_min_size(pos2(notes.left(), y), vec2(notes.width(), ROW));
            let (dark, bright) = (theme::BACKGROUND, theme::faded(theme::TEXT, 0.75));
            rows.rect_filled(key, 0.0, if black { dark } else { bright });
            if black {
                rows.rect_filled(row, 0.0, theme::faded(theme::BACKGROUND, 0.6));
            }
            if note % 12 == 0 || note % 12 == 5 {
                let line = Stroke::new(1.0_f32, theme::LINE);
                rows.hline(whole.x_range(), y + ROW, line);
            }
            if note % 12 == 0 {
                let text = format!("C{}", note / 12 - 1);
                let font = egui::FontId::proportional(9.0);
                let at = key.right_center() - vec2(2.0, 0.0);
                rows.text(at, Align2::RIGHT_CENTER, text, font, theme::BACKGROUND);
            }
        }
        let lines = painter.with_clip_rect(Rect::from_min_max(notes.min, whole.max));
        lines.rect_filled(lane, 0.0, theme::faded(theme::BACKGROUND, 0.6));
        let step = [self.grid, 1.0, 4.0];
        let step = step.into_iter().find(|s| s * area.per_beat >= 5.0);
        let step = step.unwrap_or(4.0);
        let count = (clip.beats() as f32 / step).round() as usize;
        for i in 0..=count {
            let beat = i as f32 * step;
            let near = |length: f32| (beat / length - (beat / length).round()).abs() < 1.0e-3;
            let opacity = match () {
                () if near(4.0) => 1.0,
                () if near(1.0) => 0.55,
                () => 0.25,
            };
            let color = theme::faded(theme::TEXT_DIM, opacity * 0.6);
            let stroke = Stroke::new(1.0_f32, color);
            lines.vline(area.x(beat), notes.y_range(), stroke);
        }
        let inside = painter.with_clip_rect(notes);
        let below = painter.with_clip_rect(lane);
        for n in clip.notes() {
            let chosen = self.chosen.contains(&name(n));
            let color = if chosen {
                theme::TEXT
            } else {
                theme::ACCENT_CLIP
            };
            let rect = area.rect(n).shrink2(vec2(0.5, 0.5));
            // Seldom notes are hollow, soft ones pale.
            let fill = (0.35 + 0.65 * n.velocity) * (0.15 + 0.85 * n.chance);
            let stroke = Stroke::new(1.0_f32, color);
            inside.rect(
                rect,
                2.0,
                theme::faded(color, fill),
                stroke,
                StrokeKind::Inside,
            );
            let (x, bottom) = (area.x(n.start) + 1.0, lane.bottom() - 2.0);
            let top = bottom - self.lane.get(n) * (lane.height() - 4.0);
            let stroke = Stroke::new(2.0_f32, color);
            below.vline(x, top..=bottom, stroke);
            below.circle_filled(pos2(x, top.max(lane.top() + 3.0)), 3.0, color);
        }
        let text = match self.lane {
            Lane::Velocity => "VEL",
            Lane::Chance => "CHANCE",
        };
        let at = pos2(whole.left() + 2.0, lane.center().y);
        let font = egui::FontId::proportional(9.0);
        painter.text(at, Align2::LEFT_CENTER, text, font, theme::TEXT_DIM);
        if clip.notes().is_empty() {
            let text = "Click to draw notes, or begin with IDEAS or IMPORT MIDI";
            let (font, color) = (theme::small_font(), theme::TEXT_DIM);
            inside.text(notes.center(), Align2::CENTER_CENTER, text, font, color);
        }
        if let Some(place) = place {
            let stroke = Stroke::new(1.5_f32, theme::TEXT);
            lines.vline(area.x(place), whole.y_range(), stroke);
        }
        if let (Some(Drag::Select { from }), Some(to)) =
            (&self.drag, response.interact_pointer_pos())
        {
            let frame = Rect::from_two_pos(*from, to);
            let stroke = Stroke::new(1.0_f32, theme::TEXT);
            let fill = theme::faded(theme::TEXT, 0.1);
            inside.rect(frame, 0.0, fill, stroke, StrokeKind::Inside);
        }
        self.show_cursor(ui, response, clip, area);
    }

    fn show_cursor(&self, ui: &Ui, response: &Response, clip: &Clip, area: &Area) {
        let Some(mouse) = response.hover_pos().filter(|m| area.notes.contains(*m)) else {
            return;
        };
        let on_edge = |n: &ClipNote| {
            let rect = area.rect(n);
            rect.contains(mouse) && mouse.x > rect.right() - EDGE.min(rect.width() / 3.0)
        };
        if clip.notes().iter().any(on_edge) {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
        }
    }
}

/// `before` with the named notes changed; nothing if that is what `now` already is.
fn change(
    now: &Clip,
    before: &Clip,
    names: &[Name],
    change: impl Fn(&mut ClipNote),
) -> Option<Edit> {
    let mut notes = before.notes().to_vec();
    notes
        .iter_mut()
        .filter(|n| names.contains(&name(n)))
        .for_each(change);
    let clip = Clip::new(notes, before.beats());
    let clip = (clip != *now).then(|| Arc::new(clip))?;
    Some(Edit {
        clip,
        begins: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clip(notes: &[(f32, u8)]) -> Arc<Clip> {
        let note = |&(start, note): &(f32, u8)| ClipNote {
            start,
            length: 0.5,
            note,
            velocity: 0.8,
            chance: 1.0,
        };
        Arc::new(Clip::new(notes.iter().map(note).collect(), 4))
    }

    #[test]
    fn chosen_notes_move_together_and_stay_inside() {
        let before = clip(&[(0.5, 60), (1.0, 64), (3.0, 1)]);
        let chosen: Vec<Name> = before.notes()[..2].iter().map(name).collect();
        let mut roll = PianoRoll::default();
        let edit = roll.moved(&before, &before, &chosen, -9.0, 100).unwrap();
        assert_eq!(edit.clip, clip(&[(0.0, 123), (0.5, 127), (3.0, 1)]));
        assert_eq!(roll.chosen.len(), 2);
        assert!(roll.without_chosen(&edit.clip).unwrap() == *clip(&[(3.0, 1)]));
        assert!(roll.without_chosen(&edit.clip).is_none());
        assert!(roll.moved(&before, &before, &chosen, 0.0, 0).is_none());
    }

    #[test]
    fn the_grid_begins_at_the_pattern() {
        let mut roll = PianoRoll::default();
        assert_eq!((roll.on_grid(0.24), roll.on_grid(0.25)), (0.0, 0.25));
        roll.grid = 1.0 / 3.0;
        assert_eq!(roll.on_grid(1.0), 3.0 * (1.0 / 3.0));
    }
}
