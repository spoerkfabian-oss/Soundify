//! The instrument of one oscillator: choosing and downloading it, and what it is.

use std::path::PathBuf;

use egui::{pos2, vec2, Align2, Color32, CursorIcon, Rect, RichText, Sense, Ui, Vec2};
use soundify_files::{choose_sfz, CatalogEntry, Download, Downloads, Pending, BUILT_IN, CATALOG};
use soundify_model::{
    InstrumentChoice, InstrumentSource, InstrumentStatus, OscParam, Oscillator, ParamId,
    SharedState,
};

use crate::theme;

const NAMES: [&str; 12] = [
    "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
];

/// Menu and picture of the instrument of one oscillator.
#[derive(Debug)]
pub struct InstrumentPanel {
    oscillator: Oscillator,
    opening: Option<Pending<PathBuf>>,
    /// Is chosen when its download is complete, unless another one was chosen instead of this
    /// one meanwhile.
    waiting: Option<(&'static CatalogEntry, Option<InstrumentChoice>)>,
}

/// The first built-in one, for who has not chosen any yet.
pub fn first_choice() -> InstrumentChoice {
    built_in(BUILT_IN[0])
}

fn built_in((id, name): (&str, &str)) -> InstrumentChoice {
    InstrumentChoice {
        name: name.into(),
        source: InstrumentSource::BuiltIn(id.into()),
    }
}

fn from_catalog(entry: &CatalogEntry) -> InstrumentChoice {
    InstrumentChoice {
        name: entry.name.into(),
        source: InstrumentSource::Catalog(entry.id.into()),
    }
}

fn key_name(key: u8) -> String {
    format!(
        "{}{}",
        NAMES[usize::from(key % 12)],
        i32::from(key / 12) - 1
    )
}

/// The chosen instrument, if it is one of the list and not on this computer.
fn to_download(choice: Option<&InstrumentChoice>) -> Option<&'static CatalogEntry> {
    let InstrumentSource::Catalog(id) = &choice?.source else {
        return None;
    };
    CATALOG.iter().find(|e| e.id == id && !e.is_here())
}

impl InstrumentPanel {
    /// Without an instrument yet.
    pub fn new(oscillator: Oscillator) -> Self {
        Self {
            oscillator,
            opening: None,
            waiting: None,
        }
    }

    /// Takes over what has been opened or downloaded. Call in every picture.
    pub fn take_file(&mut self, ui: &Ui, shared: &SharedState, downloads: Option<&dyn Downloads>) {
        let which = self.oscillator as usize;
        let instruments = shared.instruments();
        if let Some(opening) = self.opening.take_if(|o| o.is_done()) {
            if let Some(path) = opening.finish() {
                let name = path.file_stem().unwrap_or_default().to_string_lossy();
                let choice = InstrumentChoice {
                    name: name.into_owned(),
                    source: InstrumentSource::File(path.to_string_lossy().into_owned()),
                };
                self.waiting = None;
                instruments.set(which, Some(choice));
            }
        }
        let now = instruments.choice(which);
        self.waiting.take_if(|(_, before)| *before != now);
        if let (Some((entry, _)), Some(downloads)) = (self.waiting.clone(), downloads) {
            if downloads.state(entry).is_none() {
                self.waiting = None;
                if entry.is_here() {
                    instruments.set(which, Some(from_catalog(entry)));
                }
            }
        }
        let loading = matches!(instruments.status(which), InstrumentStatus::Loading);
        if loading || self.opening.is_some() || self.waiting.is_some() {
            ui.ctx().request_repaint();
        }
    }

    fn open(&mut self) {
        if self.opening.is_none() {
            self.opening = Some(choose_sfz());
        }
    }

    fn download(
        &mut self,
        entry: &'static CatalogEntry,
        downloads: &dyn Downloads,
        now: Option<InstrumentChoice>,
    ) {
        downloads.start(entry);
        self.waiting = Some((entry, now));
    }

    /// Menu with the name of the instrument.
    pub fn choose(&mut self, ui: &mut Ui, shared: &SharedState, downloads: Option<&dyn Downloads>) {
        let which = self.oscillator as usize;
        let instruments = shared.instruments();
        let choice = instruments.choice(which);
        let name = choice.as_ref().map_or("No instrument", |c| &c.name);
        let mut chosen = None;
        egui::ComboBox::from_id_salt(ParamId::osc(self.oscillator, OscParam::Kind))
            .width(150.0)
            .height(440.0)
            .truncate()
            .selected_text(name)
            .show_ui(ui, |ui| {
                ui.set_min_width(230.0);
                if ui.selectable_label(false, "Open SFZ file…").clicked() {
                    self.open();
                }
                if choice.is_some() && ui.selectable_label(false, "Remove").clicked() {
                    self.waiting = None;
                    instruments.set(which, None);
                }
                heading(ui, "Built in");
                for one in BUILT_IN.map(built_in) {
                    let now = choice.as_ref() == Some(&one);
                    if ui.selectable_label(now, &one.name).clicked() {
                        chosen = Some(one);
                    }
                }
                let mut group = "";
                for entry in &CATALOG {
                    if entry.group != group {
                        group = entry.group;
                        heading(ui, group);
                    }
                    let one = from_catalog(entry);
                    let now = choice.as_ref() == Some(&one);
                    if entry.is_here() {
                        if ui.selectable_label(now, entry.name).clicked() {
                            chosen = Some(one);
                        }
                        continue;
                    }
                    let text = format!("{}   ⬇ {} MB", entry.name, entry.megabytes);
                    let text = RichText::new(text).color(theme::TEXT_DIM);
                    let row = ui.selectable_label(now, text);
                    match downloads {
                        Some(downloads) => {
                            if row.on_hover_text("Click to download it").clicked() {
                                self.download(entry, downloads, choice.clone());
                            }
                        }
                        None => {
                            row.on_hover_text("Download it in the Soundify app, then it is here");
                        }
                    }
                }
            })
            .response
            .on_hover_text("The instrument this oscillator plays");
        if chosen.is_some() {
            self.waiting = None;
            instruments.set(which, chosen);
        }
    }

    /// What the instrument is and which keys play it.
    pub fn picture(
        &mut self,
        ui: &mut Ui,
        size: Vec2,
        shared: &SharedState,
        downloads: Option<&dyn Downloads>,
        accent: Color32,
    ) {
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        let painter = ui.painter().with_clip_rect(rect);
        painter.rect_filled(rect, 4.0, theme::WELL);
        let which = self.oscillator as usize;
        let instruments = shared.instruments();
        let write = |text: String, color| {
            let galley = painter.layout(text, theme::small_font(), color, rect.width() - 16.0);
            painter.galley(rect.center() - 0.5 * galley.size(), galley, color);
        };
        if let (Some((entry, _)), Some(downloads)) = (self.waiting.clone(), downloads) {
            let (text, color) = match downloads.state(entry) {
                Some(Download::Failed(problem)) => {
                    let text = format!("{}: {problem}. Click to try again.", entry.name);
                    if response.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                        downloads.start(entry);
                    }
                    (text, theme::WARNING)
                }
                state => {
                    let done = match state {
                        Some(Download::Running(bytes)) => bytes / 1_000_000,
                        _ => u64::from(entry.megabytes),
                    };
                    let all = entry.megabytes;
                    let part = (done as f32 / all as f32).min(1.0);
                    let bar = Rect::from_min_size(
                        pos2(rect.left() + 12.0, rect.bottom() - 16.0),
                        vec2(rect.width() - 24.0, 4.0),
                    );
                    painter.rect_filled(bar, 2.0, theme::faded(accent, 0.3));
                    let full = Rect::from_min_size(bar.min, vec2(part * bar.width(), 4.0));
                    painter.rect_filled(full, 2.0, accent);
                    if response.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                        downloads.stop(entry);
                        self.waiting = None;
                    }
                    let text = format!(
                        "Downloading {}: {done} of {all} MB. Click to stop.",
                        entry.name
                    );
                    (text, theme::TEXT)
                }
            };
            write(text, color);
            return;
        }
        let choice = instruments.choice(which);
        let loaded = match instruments.status(which) {
            InstrumentStatus::Ready(loaded) => loaded,
            InstrumentStatus::Loading => {
                write("Loading…".into(), theme::TEXT_DIM);
                return;
            }
            InstrumentStatus::Empty => {
                write("Choose an instrument above".into(), theme::TEXT_DIM);
                return;
            }
            InstrumentStatus::Failed(problem) => {
                let name = choice.as_ref().map_or("Instrument", |c| &c.name);
                let missing = to_download(choice.as_ref());
                let more = match (missing, downloads) {
                    (Some(_), Some(_)) => "Click to download it.",
                    (Some(_), None) => "Download it in the Soundify app, then click here.",
                    _ => "Click to try again.",
                };
                write(format!("{name}: {problem}. {more}"), theme::WARNING);
                if response.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                    match (missing, downloads) {
                        (Some(entry), Some(downloads)) => self.download(entry, downloads, choice),
                        _ if choice.is_some() => instruments.set(which, choice),
                        _ => {}
                    }
                }
                return;
            }
        };
        let name = choice.map_or(loaded.name, |c| c.name);
        let place = rect.center_top() + vec2(0.0, 22.0);
        painter.text(
            place,
            Align2::CENTER_CENTER,
            name,
            theme::title_font(),
            accent,
        );
        let keys = loaded.playable.keys();
        let range = keys.as_ref().map_or("no keys".into(), |k| {
            format!("{} to {}", key_name(*k.start()), key_name(*k.end()))
        });
        let mut text = format!("{range}, {} zones", loaded.playable.zone_count());
        if loaded.missing > 0 {
            text += &format!(", {} recordings missing", loaded.missing);
        }
        let color = if loaded.missing > 0 {
            theme::WARNING
        } else {
            theme::TEXT_DIM
        };
        let place = rect.center_top() + vec2(0.0, 44.0);
        painter.text(
            place,
            Align2::CENTER_CENTER,
            text,
            theme::small_font(),
            color,
        );
        // White keys side by side, black ones on top of them.
        let area = Rect::from_min_max(
            pos2(rect.left() + 10.0, rect.bottom() - 44.0),
            rect.right_bottom() - vec2(10.0, 12.0),
        );
        let black = |key: u8| matches!(key % 12, 1 | 3 | 6 | 8 | 10);
        // Whites below a key, from A0 to C8.
        let whites = |key: u8| (21..key).filter(|k| !black(*k)).count() as f32;
        let width = area.width() / whites(109);
        for pass in [false, true] {
            for key in (21..=108).filter(|k| black(*k) == pass) {
                let played = keys.as_ref().is_some_and(|k| k.contains(&key));
                let left = area.left() + width * whites(key) - if pass { 0.3 * width } else { 0.0 };
                let size = if pass {
                    vec2(0.6 * width, 0.6 * area.height())
                } else {
                    vec2(width - 1.0, area.height())
                };
                let color = match (played, pass) {
                    (true, false) => accent,
                    (false, false) => theme::faded(accent, 0.25),
                    (_, true) => theme::WELL,
                };
                let key = Rect::from_min_size(pos2(left, area.top()), size);
                painter.rect_filled(key, 0.5, color);
            }
        }
    }
}

fn heading(ui: &mut Ui, text: &str) {
    ui.add_space(2.0);
    let text = RichText::new(text).font(theme::small_font());
    ui.label(text.color(theme::TEXT_DIM));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_named_like_on_the_knobs() {
        assert_eq!([0, 60, 61, 127].map(key_name), ["C-1", "C4", "C#4", "G9"]);
    }

    #[test]
    fn only_missing_ones_of_the_list_are_downloaded() {
        let unknown = InstrumentChoice {
            name: "?".into(),
            source: InstrumentSource::Catalog("?".into()),
        };
        for choice in [None, Some(&first_choice()), Some(&unknown)] {
            assert_eq!(to_download(choice), None);
        }
    }
}
