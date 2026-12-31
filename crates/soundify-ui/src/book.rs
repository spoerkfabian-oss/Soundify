//! The learning book: chapters with text, real knobs and sounds to try.

use std::path::PathBuf;
use std::sync::OnceLock;

use egui::text::LayoutJob;
use egui::{vec2, RichText, TextFormat, Ui};
use soundify_model::{sound_from_text, ParamId, Snapshot};

use crate::knob::knob;
use crate::preset_panel::Presets;
use crate::sources::Sound;
use crate::theme;

const SIZE: egui::Vec2 = vec2(800.0, 440.0);
const CHAPTERS: f32 = 236.0;

/// The languages of the book.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Language {
    English,
    German,
}

impl Language {
    const ALL: [Self; 2] = [Self::English, Self::German];

    fn name(self) -> &'static str {
        match self {
            Self::English => "English",
            Self::German => "Deutsch",
        }
    }

    fn chapters(self) -> &'static [Chapter] {
        static TEXTS: [OnceLock<Vec<Chapter>>; 2] = [const { OnceLock::new() }; 2];
        let (place, text) = match self {
            Self::English => (&TEXTS[0], include_str!("../book/en.md")),
            Self::German => (&TEXTS[1], include_str!("../book/de.md")),
        };
        place.get_or_init(|| read(text))
    }

    /// What was chosen last, or what the system speaks.
    fn usual() -> Self {
        let saved = file().and_then(|f| std::fs::read_to_string(f).ok());
        let saved = saved.and_then(|s| Self::ALL.into_iter().find(|l| l.name() == s.trim()));
        saved.unwrap_or_else(|| {
            let system = ["LC_ALL", "LC_MESSAGES", "LANG"]
                .iter()
                .find_map(|name| std::env::var(name).ok().filter(|v| !v.is_empty()));
            if system.is_some_and(|s| s.starts_with("de")) {
                Self::German
            } else {
                Self::English
            }
        })
    }

    fn remember(self) {
        if let Some(file) = file() {
            // Best effort: next time the other language is one click away.
            let _ = soundify_files::write_whole(&file, self.name());
        }
    }
}

/// App and plugin share it.
fn file() -> Option<PathBuf> {
    Some(soundify_files::settings_folder()?.join("book_language.txt"))
}

#[derive(Debug, PartialEq)]
struct Chapter {
    name: &'static str,
    parts: Vec<Part>,
}

#[derive(Debug, PartialEq)]
enum Part {
    Heading(&'static str),
    Text(&'static str),
    Item(&'static str),
    Knobs(Vec<&'static str>),
    Try {
        name: &'static str,
        settings: &'static str,
    },
}

/// The format is described in `book/README.md`.
fn read(text: &'static str) -> Vec<Chapter> {
    let mut chapters: Vec<Chapter> = Vec::new();
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let (sign, rest) = line.split_once(' ').unwrap_or((line, ""));
        let part = match sign {
            "#" => {
                chapters.push(Chapter {
                    name: rest,
                    parts: Vec::new(),
                });
                continue;
            }
            "##" => Part::Heading(rest),
            "-" => Part::Item(rest),
            "=" => Part::Knobs(rest.split_whitespace().collect()),
            ">" => {
                let (name, settings) = rest.split_once('|').unwrap_or((rest, ""));
                Part::Try {
                    name: name.trim(),
                    settings: settings.trim(),
                }
            }
            _ => Part::Text(line),
        };
        if let Some(chapter) = chapters.last_mut() {
            chapter.parts.push(part);
        }
    }
    chapters
}

/// The book and its window.
#[derive(Debug, Default)]
pub struct Book {
    open: bool,
    chapter: usize,
    /// Known once the book was opened.
    language: Option<Language>,
    /// The sound from before the first one of the book.
    before: Option<Snapshot>,
}

impl Book {
    /// Draws the button that opens and closes the book.
    pub fn button(&mut self, ui: &mut Ui) {
        let text = RichText::new("?").font(theme::title_font());
        let button = egui::Button::new(text)
            .min_size(vec2(28.0, 28.0))
            .selected(self.open);
        let hint = "Learning book: how to make sounds\nLernbuch: So baust du Klänge";
        if ui.add(button).on_hover_text(hint).clicked() {
            self.open = !self.open;
        }
    }

    /// Draws the window if it is open.
    pub fn show(&mut self, ctx: &egui::Context, sound: &Sound, presets: &mut Presets) {
        if !self.open {
            self.before = None;
            return;
        }
        let language = *self.language.get_or_insert_with(Language::usual);
        let german = language == Language::German;
        let mut open = true;
        let place = ctx.screen_rect().center() - 0.5 * SIZE - vec2(0.0, 20.0);
        egui::Window::new(if german { "Lernbuch" } else { "Learning book" })
            .id(egui::Id::new("learning book"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_pos(place)
            .fixed_size(SIZE)
            .show(ctx, |ui| {
                ui.set_min_size(SIZE);
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(CHAPTERS);
                        self.contents(ui, language);
                    });
                    ui.separator();
                    ui.vertical(|ui| {
                        egui::ScrollArea::vertical()
                            // Every chapter begins at its top.
                            .id_salt(self.chapter)
                            .auto_shrink(false)
                            .show(ui, |ui| self.page(ui, sound, presets, language));
                    });
                });
            });
        self.open = open;
    }

    fn contents(&mut self, ui: &mut Ui, language: Language) {
        ui.spacing_mut().item_spacing.y = 2.0;
        for (i, chapter) in language.chapters().iter().enumerate() {
            let name = format!("{}  {}", i + 1, chapter.name);
            if ui.selectable_label(i == self.chapter, name).clicked() {
                self.chapter = i;
            }
        }
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            for l in Language::ALL {
                if ui.selectable_label(l == language, l.name()).clicked() && l != language {
                    self.language = Some(l);
                    l.remember();
                }
            }
        });
    }

    fn page(&mut self, ui: &mut Ui, sound: &Sound, presets: &mut Presets, language: Language) {
        let german = language == Language::German;
        let chapters = language.chapters();
        let Some(chapter) = chapters.get(self.chapter) else {
            return;
        };
        ui.spacing_mut().item_spacing.y = 7.0;
        ui.label(RichText::new(chapter.name).size(20.0).strong());
        for part in &chapter.parts {
            match part {
                Part::Heading(text) => {
                    ui.add_space(6.0);
                    ui.label(RichText::new(*text).size(15.0).color(theme::ACCENT_MAIN));
                }
                Part::Text(text) => {
                    ui.label(marked(text));
                }
                Part::Item(text) => {
                    ui.horizontal_top(|ui| {
                        ui.add_space(6.0);
                        ui.label("•");
                        ui.add(egui::Label::new(marked(text)).wrap());
                    });
                }
                Part::Knobs(keys) => {
                    ui.horizontal(|ui| {
                        for id in keys.iter().filter_map(|k| parameter(k)) {
                            knob(ui, sound, id, theme::ACCENT_MAIN);
                        }
                    });
                }
                Part::Try { name, settings } => {
                    let text = format!("▶  {name}");
                    let button =
                        egui::Button::new(text).fill(theme::faded(theme::ACCENT_MAIN, 0.3));
                    let hint = if german {
                        "Lädt diesen Klang. Spiel dann ein paar Tasten."
                    } else {
                        "Loads this sound. Then play some keys."
                    };
                    if ui.add(button).on_hover_text(hint).clicked() {
                        if self.before.is_none() {
                            self.before = Some(presets.now(sound));
                        }
                        presets.put_on(sound, &sound_from_text(name, settings).0);
                    }
                }
            }
        }
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            if self.chapter + 1 < chapters.len() {
                let next = if german { "Weiter ⏵" } else { "Next ⏵" };
                if ui.button(next).clicked() {
                    self.chapter += 1;
                }
            }
            let back = if german {
                "Zurück zu meinem Klang"
            } else {
                "Back to my sound"
            };
            if self.before.is_some() && ui.button(back).clicked() {
                if let Some(before) = self.before.take() {
                    presets.bring_back(sound, &before);
                }
            }
        });
    }
}

fn parameter(key: &str) -> Option<ParamId> {
    ParamId::all().find(|id| id.spec().key == key)
}

/// Text in which `**name**` stands out.
fn marked(text: &str) -> LayoutJob {
    let mut job = LayoutJob::default();
    for (i, part) in text.split("**").enumerate() {
        let color = if i % 2 == 1 {
            theme::ACCENT_LFO
        } else {
            theme::TEXT
        };
        job.append(
            part,
            0.0,
            TextFormat {
                font_id: egui::FontId::proportional(13.0),
                color,
                line_height: Some(18.0),
                ..TextFormat::default()
            },
        );
    }
    job
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Everything but the words.
    fn skeleton(chapters: &[Chapter]) -> Vec<Vec<String>> {
        let part = |p: &Part| match p {
            Part::Heading(_) => "heading".into(),
            Part::Text(_) => "text".into(),
            Part::Item(_) => "item".into(),
            Part::Knobs(keys) => keys.join(" "),
            Part::Try { settings, .. } => (*settings).to_owned(),
        };
        let chapter = |c: &Chapter| c.parts.iter().map(part).collect();
        chapters.iter().map(chapter).collect()
    }

    #[test]
    fn both_languages_teach_the_same() {
        let [english, german] = Language::ALL.map(|l| skeleton(l.chapters()));
        assert_eq!(english.len(), 13);
        assert_eq!(english, german);
    }

    #[test]
    fn every_sound_knob_and_mark_makes_sense() {
        for chapter in Language::ALL.iter().flat_map(|l| l.chapters()) {
            for part in &chapter.parts {
                match part {
                    Part::Try { name, settings } => {
                        assert_eq!(sound_from_text(name, settings).1, [""; 0], "{name}");
                    }
                    Part::Knobs(keys) => {
                        assert!(keys.iter().all(|k| parameter(k).is_some()), "{keys:?}");
                    }
                    Part::Text(t) | Part::Item(t) => {
                        assert_eq!(t.matches("**").count() % 2, 0, "{t}");
                    }
                    Part::Heading(_) => {}
                }
            }
        }
    }
}
