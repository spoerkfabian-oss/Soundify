//! Piano on the screen, played with the mouse or the computer keyboard.

use egui::{pos2, vec2, Align2, Color32, Key, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2};
use soundify_model::Keys;

use crate::theme;

/// First note of the keyboard (C1) and number of octaves.
const FIRST_NOTE: u8 = 24;
const OCTAVES: u8 = 6;
const WHITE_KEYS: [u8; 7] = [0, 2, 4, 5, 7, 9, 11];
/// Black keys: semitone and the white key they sit behind the right edge of.
const BLACK_KEYS: [(u8, u8); 5] = [(1, 0), (3, 1), (6, 3), (8, 4), (10, 5)];
const BLACK_HEIGHT: f32 = 0.62;
const BLACK_WIDTH: f32 = 0.6;
/// Colour of a key that is down, and how far its light reaches.
const LIT: Color32 = Color32::from_rgb(0x1f, 0x8b, 0xff);
const GLOW: f32 = 7.0;
const NOTE_NAMES: [&str; 12] = [
    "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
];

/// Computer keys and the semitones they play: the middle letter row is the white keys, the
/// row above the black ones. Y and Z share a note, because they are swapped between
/// English and German keyboards.
const COMPUTER_KEYS: [(Key, u8); 18] = [
    (Key::A, 0),
    (Key::W, 1),
    (Key::S, 2),
    (Key::E, 3),
    (Key::D, 4),
    (Key::F, 5),
    (Key::T, 6),
    (Key::G, 7),
    (Key::Y, 8),
    (Key::Z, 8),
    (Key::H, 9),
    (Key::U, 10),
    (Key::J, 11),
    (Key::K, 12),
    (Key::O, 13),
    (Key::L, 14),
    (Key::P, 15),
    (Key::Semicolon, 16),
];
/// Octave (0 = C1) that the computer keys start with, and the highest one.
const START_OCTAVE: u8 = 2;
const LAST_OCTAVE: u8 = OCTAVES - 1;

/// State of the piano.
#[derive(Debug)]
pub struct Keyboard {
    octave: u8,
    /// Notes started by computer keys, by key. They keep their note when the octave changes.
    down: [Option<u8>; COMPUTER_KEYS.len()],
    last: Keys,
    computer_keys: bool,
}

impl Keyboard {
    /// `computer_keys`: whether letters on the computer keyboard play notes. Only useful in
    /// a window that is told when it loses the focus; otherwise notes would hang.
    pub fn new(computer_keys: bool) -> Self {
        Self {
            octave: START_OCTAVE,
            down: [None; COMPUTER_KEYS.len()],
            last: 0,
            computer_keys,
        }
    }

    /// Draws the piano, with the notes lit that are held here or are `sounding`. Returns the
    /// notes held here now and those pressed since the last call.
    pub fn show(&mut self, ui: &mut Ui, size: Vec2, sounding: Keys) -> (Keys, Keys) {
        let (rect, response) = ui.allocate_exact_size(size, Sense::drag());
        let mouse = response
            .is_pointer_button_down_on()
            .then(|| ui.input(|i| i.pointer.interact_pos()))
            .flatten()
            .and_then(|p| note_at(rect, p));
        if self.computer_keys {
            self.read_computer_keys(ui);
        }
        let held = self
            .down
            .iter()
            .flatten()
            .chain(&mouse)
            .fold(0, |keys: Keys, note| keys | 1 << note);
        let pressed = held & !self.last;
        self.last = held;
        self.paint(ui, rect, held | sounding);
        (held, pressed)
    }

    fn read_computer_keys(&mut self, ui: &Ui) {
        // Letters used with Ctrl are not notes, nor those that a text field takes. Without focus
        // the release of a key is never reported.
        let playable = !is_typing(ui.ctx())
            && ui.input(|i| i.focused && !i.modifiers.command && !i.modifiers.alt);
        if !playable {
            self.down = [None; COMPUTER_KEYS.len()];
            return;
        }
        ui.input(|i| {
            if i.key_pressed(Key::ArrowLeft) {
                self.octave = self.octave.saturating_sub(1);
            }
            if i.key_pressed(Key::ArrowRight) {
                self.octave = (self.octave + 1).min(LAST_OCTAVE);
            }
            for (down, (key, semitone)) in self.down.iter_mut().zip(COMPUTER_KEYS) {
                let note = FIRST_NOTE + 12 * self.octave + semitone;
                *down = i.key_down(key).then(|| down.unwrap_or(note));
            }
        });
    }

    fn paint(&self, ui: &Ui, rect: Rect, lit: Keys) {
        let painter = ui.painter();
        let border = Stroke::new(1.0_f32, theme::WELL);
        let is_lit = |note: u8| lit >> note & 1 == 1;
        let key = |area: Rect, color: Color32| {
            painter.rect(area, 2.0, color, border, StrokeKind::Inside);
        };
        for (_, area) in white_keys(rect) {
            key(area, theme::TEXT);
        }
        // Light falls on the white keys beside, never on the black ones in front.
        for (note, area) in white_keys(rect).filter(|(note, _)| is_lit(*note)) {
            lit_key(ui, rect, area, note);
        }
        for (_, area) in black_keys(rect) {
            key(area, theme::BACKGROUND);
        }
        for (note, area) in black_keys(rect).filter(|(note, _)| is_lit(*note)) {
            lit_key(ui, rect, area, note);
        }
        for octave in 0..OCTAVES {
            let Some((note, area)) = white_keys(rect).nth(usize::from(octave) * 7) else {
                continue;
            };
            if is_lit(note) {
                // Its name stands there already.
                continue;
            }
            // The octave the computer keys play is marked.
            let (text, color) = if self.computer_keys && octave == self.octave {
                (format!("C{} A", note / 12 - 1), theme::BACKGROUND)
            } else {
                (format!("C{}", note / 12 - 1), theme::LINE)
            };
            let at = area.left_bottom() + vec2(3.0, -2.0);
            painter.text(at, Align2::LEFT_BOTTOM, text, theme::small_font(), color);
        }
    }
}

/// A key that is down: coloured, with a light around it and its name.
fn lit_key(ui: &Ui, piano: Rect, area: Rect, note: u8) {
    let painter = ui.painter().with_clip_rect(piano);
    let glow = egui::epaint::Shadow {
        offset: [0, 0],
        blur: 2 * GLOW as u8,
        spread: 2,
        color: LIT.gamma_multiply(0.7),
    };
    painter.add(glow.as_shape(area, 2.0));
    let rim = Stroke::new(1.5_f32, theme::ACCENT_MAIN);
    painter.rect(area, 2.0, LIT, rim, StrokeKind::Inside);
    let name = NOTE_NAMES[usize::from(note % 12)];
    let at = area.center_bottom() - vec2(0.0, 3.0);
    let font = theme::small_font();
    painter.text(at, Align2::CENTER_BOTTOM, name, font, Color32::WHITE);
}

fn white_width(rect: Rect) -> f32 {
    rect.width() / (f32::from(OCTAVES) * 7.0)
}

fn white_keys(rect: Rect) -> impl Iterator<Item = (u8, Rect)> {
    let width = white_width(rect);
    (0..OCTAVES).flat_map(move |octave| {
        (0_u8..).zip(WHITE_KEYS).map(move |(i, semitone)| {
            let x = rect.left() + width * f32::from(octave * 7 + i);
            let area = Rect::from_min_size(pos2(x, rect.top()), vec2(width, rect.height()));
            (FIRST_NOTE + 12 * octave + semitone, area)
        })
    })
}

fn black_keys(rect: Rect) -> impl Iterator<Item = (u8, Rect)> {
    let width = white_width(rect);
    (0..OCTAVES).flat_map(move |octave| {
        BLACK_KEYS.map(move |(semitone, white)| {
            let edge = rect.left() + width * f32::from(octave * 7 + white + 1);
            let size = vec2(width * BLACK_WIDTH, rect.height() * BLACK_HEIGHT);
            let area = Rect::from_min_size(pos2(edge - size.x / 2.0, rect.top()), size);
            (FIRST_NOTE + 12 * octave + semitone, area)
        })
    })
}

/// The key under the mouse; black keys lie on top.
fn note_at(rect: Rect, at: Pos2) -> Option<u8> {
    black_keys(rect)
        .chain(white_keys(rect))
        .find(|(_, area)| area.contains(at))
        .map(|(note, _)| note)
}

/// Whether a text field takes the keys.
pub(crate) fn is_typing(ctx: &egui::Context) -> bool {
    let focus = ctx.memory(|m| m.focused());
    focus.is_some_and(|id| egui::text_edit::TextEditState::load(ctx, id).is_some())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect() -> Rect {
        Rect::from_min_size(pos2(0.0, 0.0), vec2(840.0, 60.0))
    }

    #[test]
    fn the_mouse_finds_white_and_black_keys() {
        // White keys are 20 wide.
        assert_eq!(note_at(rect(), pos2(5.0, 55.0)), Some(24));
        assert_eq!(note_at(rect(), pos2(20.0, 10.0)), Some(25));
        assert_eq!(note_at(rect(), pos2(19.0, 55.0)), Some(24));
        assert_eq!(note_at(rect(), pos2(145.0, 55.0)), Some(36));
        assert_eq!(note_at(rect(), pos2(-5.0, 55.0)), None);
        assert_eq!(note_at(rect(), pos2(5.0, 90.0)), None);
    }

    #[test]
    fn all_keys_are_valid_midi_notes() {
        let highest = FIRST_NOTE + 12 * LAST_OCTAVE + 16;
        assert!(highest < 128);
    }

    /// Runs one interface frame with these events.
    fn frame(k: &mut Keyboard, ctx: &egui::Context, events: Vec<egui::Event>) -> (Keys, Keys) {
        let mut out = (0, 0);
        let input = egui::RawInput {
            events,
            focused: true,
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                out = k.show(ui, vec2(840.0, 60.0), 0);
            });
        });
        out
    }

    fn key(key: Key, pressed: bool) -> egui::Event {
        egui::Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: Default::default(),
        }
    }

    #[test]
    fn a_note_keeps_its_pitch_when_the_octave_changes() {
        let (mut k, ctx) = (Keyboard::new(true), egui::Context::default());
        let c3 = 1 << 48;
        assert_eq!(frame(&mut k, &ctx, vec![key(Key::A, true)]), (c3, c3));
        assert_eq!(
            frame(&mut k, &ctx, vec![key(Key::ArrowRight, true)]),
            (c3, 0)
        );
        assert_eq!(frame(&mut k, &ctx, vec![key(Key::A, false)]), (0, 0));
        let c4 = 1 << 60;
        assert_eq!(frame(&mut k, &ctx, vec![key(Key::A, true)]), (c4, c4));
    }

    #[test]
    fn a_text_field_takes_the_letters() {
        let (mut k, ctx) = (Keyboard::new(true), egui::Context::default());
        let field = egui::Id::new("some field");
        ctx.memory_mut(|m| m.request_focus(field));
        egui::text_edit::TextEditState::default().store(&ctx, field);
        assert_eq!(frame(&mut k, &ctx, vec![key(Key::A, true)]), (0, 0));
    }

    #[test]
    fn a_focused_button_does_not_silence_the_keys() {
        let (mut k, ctx) = (Keyboard::new(true), egui::Context::default());
        ctx.memory_mut(|m| m.request_focus(egui::Id::new("some button")));
        assert_ne!(frame(&mut k, &ctx, vec![key(Key::A, true)]).0, 0);
    }

    #[test]
    fn computer_keys_can_be_switched_off() {
        let (mut k, ctx) = (Keyboard::new(false), egui::Context::default());
        assert_eq!(frame(&mut k, &ctx, vec![key(Key::A, true)]), (0, 0));
    }

    #[test]
    fn losing_the_focus_releases_the_keys() {
        let (mut k, ctx) = (Keyboard::new(true), egui::Context::default());
        frame(&mut k, &ctx, vec![key(Key::A, true)]);
        let events = vec![egui::Event::WindowFocused(false)];
        let input = egui::RawInput {
            events,
            focused: false,
            ..Default::default()
        };
        let mut held = 1;
        let _ = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                held = k.show(ui, vec2(840.0, 60.0), 0).0;
            });
        });
        assert_eq!(held, 0);
    }
}
