//! Presets: the bar in the header with steps back and A/B, and the page to find and save them.

use std::collections::BTreeSet;
use std::path::PathBuf;

use egui::{vec2, Align2, Color32, Key, Modifiers, RichText, Sense, Ui, Vec2};
use soundify_files::{read_preset, write_whole, PresetFile, PresetFolder};
use soundify_model::{factory_presets, random_sound, vary};
use soundify_model::{History, ParamAccess, Preset, SharedState, Snapshot, RANDOM_SOUNDS};

use crate::editor::section;
use crate::keyboard::is_typing;
use crate::sources::Sound;
use crate::theme;

const ROW: f32 = 24.0;
const CATEGORIES_WIDTH: f32 = 132.0;
const COLUMNS: usize = 5;
/// The user was at work so many pictures after the last click or key: what it changed shows
/// one picture later, in a DAW even later.
const AFTER_TOUCH: u32 = 20;

/// What the list shows.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Group {
    All,
    Favourites,
    Own,
    Category(String),
}

/// Where a preset comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Source {
    /// Place in the list of factory presets.
    Factory(usize),
    File(PathBuf),
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Entry {
    category: String,
    name: String,
    source: Source,
}

impl Entry {
    /// Name in the list of favourites.
    fn key(&self) -> String {
        match self.source {
            Source::Factory(_) => format!("factory/{}", self.name),
            Source::File(_) => format!("{}/{}", self.category, self.name),
        }
    }
}

/// Everything about presets that is not part of the sound.
#[derive(Debug)]
pub struct Presets {
    history: History,
    /// Counts down after a click or key.
    touched: u32,
    /// How often controls of MIDI keyboards had turned a knob in the last picture.
    turns: u64,
    /// They count as turning until then, in seconds.
    turned_until: Option<f64>,
    /// The two sounds to compare, and which one is heard. That one is kept only when leaving.
    sides: [Option<Snapshot>; 2],
    side: usize,
    /// The preset as it was loaded, to see changes.
    loaded: Option<Snapshot>,
    /// It was loaded, but the DAW may still be moving knobs.
    fresh: bool,
    current: Option<Source>,
    /// While a sound of the learning book plays, and until the next one after that.
    lesson: Option<Lesson>,
    folder: Option<PresetFolder>,
    entries: Vec<Entry>,
    favourites: BTreeSet<String>,
    group: Group,
    search: String,
    name: String,
    category: String,
    message: Option<String>,
    /// A file that would be replaced or deleted by a second click.
    asked: Option<(Question, PathBuf)>,
    /// How far random sounds go: at 1 they are completely new, below they come from this one.
    wildness: f32,
    /// Ctrl+Z only where no DAW wants it.
    keys: bool,
}

/// A sound of the learning book, and what it stands in for.
#[derive(Debug)]
struct Lesson {
    name: String,
    own: Own,
}

/// The user's sound with its place among the presets.
#[derive(Debug)]
struct Own {
    sound: Snapshot,
    changed: bool,
    loaded: Option<Snapshot>,
    current: Option<Source>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Question {
    Replace,
    Delete,
}

impl Presets {
    /// `keys`: whether Ctrl+Z and Ctrl+Y go back and forth.
    pub fn new(keys: bool) -> Self {
        let mut new = Self {
            wildness: 1.0,
            history: History::default(),
            touched: 0,
            turns: 0,
            turned_until: None,
            sides: [None, None],
            side: 0,
            loaded: None,
            fresh: true,
            current: None,
            lesson: None,
            folder: None,
            entries: Vec::new(),
            favourites: BTreeSet::new(),
            group: Group::All,
            search: String::new(),
            name: String::new(),
            category: "My Sounds".into(),
            message: None,
            asked: None,
            keys,
        };
        new.use_folder(PresetFolder::usual());
        new
    }

    fn use_folder(&mut self, folder: Option<PresetFolder>) {
        let wildness = folder.as_ref().and_then(PresetFolder::wildness);
        self.wildness = wildness.unwrap_or(1.0);
        self.folder = folder;
    }

    /// Reads which presets there are.
    fn list(&mut self) {
        soundify_profiling::zone!("List presets");
        let factory = factory_presets().iter().enumerate().map(|(i, p)| Entry {
            category: p.category.into(),
            name: p.name.into(),
            source: Source::Factory(i),
        });
        let files = self.folder.as_ref().map(PresetFolder::list);
        let own = files.unwrap_or_default().into_iter().map(|f| Entry {
            category: f.category,
            name: f.name,
            source: Source::File(f.path),
        });
        self.entries = factory.chain(own).collect();
        let favourites = self.folder.as_ref().map(PresetFolder::favourites);
        if let Some(Ok(favourites)) = favourites {
            self.favourites = favourites;
        }
    }

    /// Whether a control of a MIDI keyboard turns a knob. It does not say when it is let go, so
    /// it counts as turning for a moment longer.
    fn midi_turns(&mut self, ui: &Ui, shared: &SharedState) -> bool {
        /// Seconds.
        const PAUSE: f64 = 0.5;
        let (turns, now) = (shared.midi_knobs().turns(), ui.input(|i| i.time));
        if turns != self.turns {
            self.turns = turns;
            self.turned_until = Some(now + PAUSE);
        }
        self.turned_until.is_some_and(|until| now < until)
    }

    /// Notices changes of the sound. Call in every picture, before anything is drawn.
    pub fn watch(&mut self, ui: &Ui, params: &dyn ParamAccess, shared: &SharedState) {
        let turned = self.midi_turns(ui, shared);
        let (down, touched, scrolls) = ui.input(|i| {
            let keys = i
                .events
                .iter()
                .any(|e| matches!(e, egui::Event::Key { .. }));
            let scrolls = i.smooth_scroll_delta != Vec2::ZERO;
            let pointer = i.pointer.any_released() || i.pointer.any_pressed();
            (i.pointer.any_down(), pointer || keys || scrolls, scrolls)
        });
        // One movement is one step, however long it takes.
        let busy = down || scrolls || turned;
        if touched || busy {
            self.touched = AFTER_TOUCH;
        }
        if !busy {
            self.history.watch(params, shared, self.touched > 0);
            self.touched = self.touched.saturating_sub(1);
        }
        if self.fresh && !self.history.is_settling() {
            self.fresh = false;
            self.loaded = Some(Snapshot::take(params, shared));
        }
        if self.keys && !is_typing(ui.ctx()) {
            let pressed = |modifiers, key| ui.input_mut(|i| i.consume_key(modifiers, key));
            // The one with more keys first, or the other one would take it.
            let forth = pressed(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z)
                || pressed(Modifiers::COMMAND, Key::Y);
            if forth {
                self.history.redo(params, shared);
            } else if pressed(Modifiers::COMMAND, Key::Z) {
                self.history.undo(params, shared);
            }
        }
    }

    /// The bar with the name. Returns whether the page was asked for.
    pub fn bar(&mut self, ui: &mut Ui, sound: &Sound, open: bool) -> bool {
        let (params, shared) = (sound.params, sound.shared);
        let mut asked = false;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 3.0;
            ui.spacing_mut().button_padding.x = 4.0;
            if ui.button("⏴").on_hover_text("Previous preset").clicked() {
                self.go(params, shared, -1);
            }
            let rest = 5.0 * 27.0 + 6.0;
            let name = shared.preset_name();
            let changed = self.is_changed(params, shared);
            let name = match (name.is_empty(), changed) {
                (true, _) => "Presets".to_owned(),
                (_, true) => format!("{name} *"),
                _ => name,
            };
            let width = (ui.available_width() - rest).max(60.0);
            let button = egui::Button::new(RichText::new(name).color(theme::ACCENT_MAIN))
                .truncate()
                .selected(open)
                .min_size(vec2(width, 22.0));
            let button = ui.add_sized(vec2(width, 22.0), button);
            asked = button.on_hover_text("Find and save presets").clicked();
            if ui.button("⏵").on_hover_text("Next preset").clicked() {
                self.go(params, shared, 1);
            }
            let undo = ui.add_enabled(self.history.can_undo(), egui::Button::new("⟲"));
            if undo.on_hover_text("Undo (Ctrl+Z)").clicked() {
                self.history.undo(params, shared);
            }
            let redo = ui.add_enabled(self.history.can_redo(), egui::Button::new("⟳"));
            if redo.on_hover_text("Redo (Ctrl+Y)").clicked() {
                self.history.redo(params, shared);
            }
            let side = ui.button(["A", "B"][self.side]).on_hover_text(
                "Compare two sounds: click to change between A and B.\nRight click: copy this one to the other side",
            );
            if side.clicked() {
                self.change_side(params, shared);
            }
            if side.secondary_clicked() {
                self.sides[1 - self.side] = Some(Snapshot::take_with_instruments(params, shared));
            }
            let dice = ui.button("🎲").on_hover_text(format!(
                "A sound by chance: {}.\nRight click: choose how wild",
                in_words(self.wildness)
            ));
            if dice.clicked() {
                self.roll(params, shared, by_chance());
            }
            dice.context_menu(|ui| {
                if self.choose_wildness(ui) {
                    self.roll(params, shared, by_chance());
                }
            });
        });
        asked
    }

    fn keep_wildness(&self) {
        if let Some(folder) = &self.folder {
            // Best effort: next time it is one click away.
            let _ = folder.keep_wildness(self.wildness);
        }
    }

    /// The menu of the dice. Returns whether to roll.
    fn choose_wildness(&mut self, ui: &mut Ui) -> bool {
        ui.set_min_width(210.0);
        ui.label("How wild");
        let mut percent = (self.wildness * 100.0).round();
        let slider = egui::Slider::new(&mut percent, 0.0..=100.0).suffix(" %");
        let slider = ui.add(slider.fixed_decimals(0));
        if slider.changed() {
            self.wildness = percent / 100.0;
        }
        if slider.drag_stopped() || slider.changed() && !slider.dragged() {
            self.keep_wildness();
        }
        let words = RichText::new(in_words(self.wildness)).font(theme::small_font());
        ui.label(words.color(theme::TEXT_DIM));
        // The menu stays open, to try again at once.
        ui.button("🎲 Roll").clicked()
    }

    /// Plays a sound by chance, as wild as chosen. Undo brings the one before back.
    fn roll(&mut self, params: &dyn ParamAccess, shared: &SharedState, number: u32) {
        soundify_profiling::zone!("Random sound");
        if self.wildness < 1.0 {
            let wildness = self.wildness;
            let change = |params: &dyn ParamAccess| vary(params, shared, number, wildness);
            self.history.exchange(params, shared, change);
            return;
        }
        let sound = random_sound(number);
        let change = |params: &dyn ParamAccess| sound.apply(params, shared);
        self.history.exchange(params, shared, change);
        (self.fresh, self.current, self.message) = (true, None, None);
        sound.name().clone_into(&mut self.name);
    }

    fn change_side(&mut self, params: &dyn ParamAccess, shared: &SharedState) {
        self.sides[self.side] = Some(Snapshot::take_with_instruments(params, shared));
        self.side = 1 - self.side;
        // The first time both are the same.
        if let Some(other) = &self.sides[self.side] {
            self.history
                .exchange(params, shared, |params| other.apply(params, shared));
        }
    }

    /// Entries of the group that contain what was typed.
    fn shown(&self) -> Vec<Entry> {
        let words = self.search.to_lowercase();
        let fits = |e: &&Entry| {
            let group = match &self.group {
                Group::All => true,
                Group::Favourites => self.favourites.contains(&e.key()),
                Group::Own => matches!(e.source, Source::File(_)),
                Group::Category(name) => e.category == *name,
            };
            let text = format!("{} {}", e.name, e.category).to_lowercase();
            group && words.split_whitespace().all(|w| text.contains(w))
        };
        self.entries.iter().filter(fits).cloned().collect()
    }

    /// Loads the one before or after the current one.
    fn go(&mut self, params: &dyn ParamAccess, shared: &SharedState, way: isize) {
        if self.entries.is_empty() {
            self.list();
        }
        let shown = self.shown();
        let now = shown
            .iter()
            .position(|e| Some(&e.source) == self.current.as_ref());
        let count = shown.len() as isize;
        let next = match now {
            Some(now) => now as isize + way,
            None if way < 0 => -1,
            None => 0,
        };
        if count > 0 {
            let entry = shown[next.rem_euclid(count) as usize].clone();
            self.load(params, shared, &entry);
        }
    }

    /// Whether a sound of the learning book plays. A preset, a project or undo replaces it.
    pub fn in_lesson(&self, shared: &SharedState) -> bool {
        let lesson = self.lesson.as_ref();
        lesson.is_some_and(|l| l.name == shared.preset_name())
    }

    /// Plays a sound of the learning book and keeps the user's own one.
    pub fn start_lesson(&mut self, sound: &Sound, preset: &Preset) {
        let (params, shared) = (sound.params, sound.shared);
        let own = match self.lesson.take() {
            Some(lesson) if lesson.name == shared.preset_name() => lesson.own,
            _ => Own {
                sound: self.history.current(params, shared),
                changed: self.is_changed(params, shared),
                loaded: self.loaded.clone(),
                current: self.current.clone(),
            },
        };
        let change = |params: &dyn ParamAccess| preset.apply(params, shared);
        self.history.exchange(params, shared, change);
        (self.fresh, self.current) = (true, None);
        let name = preset.name().to_owned();
        self.lesson = Some(Lesson { name, own });
    }

    /// Goes back to the sound from before the learning book.
    pub fn end_lesson(&mut self, sound: &Sound) {
        let Some(Lesson { own, .. }) = self.lesson.take() else {
            return;
        };
        let change = |params: &dyn ParamAccess| own.sound.apply(params, sound.shared);
        self.history.exchange(sound.params, sound.shared, change);
        self.current = own.current;
        self.fresh = !own.changed;
        if own.changed {
            self.loaded = own.loaded;
        }
    }

    /// Whether the sound differs from the preset as it was loaded.
    fn is_changed(&self, params: &dyn ParamAccess, shared: &SharedState) -> bool {
        let loaded = self.loaded.as_ref();
        !self.fresh && loaded.is_some_and(|l| !l.is_current(params, shared))
    }

    fn load(&mut self, params: &dyn ParamAccess, shared: &SharedState, entry: &Entry) {
        soundify_profiling::zone!("Load preset");
        self.asked = None;
        let preset = match &entry.source {
            Source::Factory(i) => factory_presets()
                .get(*i)
                .map(|p| p.preset())
                .ok_or_else(String::new),
            Source::File(path) => read_preset(path)
                .map_err(|e| e.to_string())
                .and_then(|text| Preset::from_text(&text).map_err(|e| e.to_string())),
        };
        let mut preset = match preset {
            Ok(preset) => preset,
            Err(problem) => {
                self.message = Some(format!("{}: {problem}", entry.name));
                return;
            }
        };
        // Files can be renamed outside.
        preset.set_name(&entry.name);
        let change = |params: &dyn ParamAccess| preset.apply(params, shared);
        let problems = self.history.exchange(params, shared, change);
        self.message =
            (!problems.is_empty()).then(|| format!("{}: a part of it cannot be read", entry.name));
        self.fresh = true;
        self.current = Some(entry.source.clone());
        if matches!(entry.source, Source::File(_)) {
            self.name.clone_from(&entry.name);
            self.category.clone_from(&entry.category);
        }
    }

    fn save(&mut self, params: &dyn ParamAccess, shared: &SharedState, file: PresetFile) {
        soundify_profiling::zone!("Save preset");
        let before = shared.preset_name();
        shared.set_preset_name(&file.name);
        let text = self.history.current(params, shared).to_preset().to_text();
        match write_whole(&file.path, &text) {
            Ok(()) => {
                self.message = Some(format!("Saved as {}", file.name));
                self.current = Some(Source::File(file.path));
                self.fresh = true;
            }
            Err(e) => {
                shared.set_preset_name(&before);
                self.message = Some(format!("Could not be saved: {e}"));
            }
        }
        self.list();
    }

    /// Whether the page has just been opened: then it looks for files again.
    pub fn open(&mut self) {
        self.list();
        self.message = None;
        self.asked = None;
    }

    /// The page to find and save presets.
    pub fn show(&mut self, ui: &mut Ui, sound: &Sound, height: f32) {
        section(ui, |ui| {
            ui.set_height(height - 20.0);
            ui.horizontal(|ui| self.top(ui, sound));
            ui.separator();
            ui.horizontal_top(|ui| {
                let left = vec2(CATEGORIES_WIDTH, ui.available_height());
                let layout = egui::Layout::top_down_justified(egui::Align::Min);
                ui.allocate_ui_with_layout(left, layout, |ui| self.groups(ui));
                ui.separator();
                ui.vertical(|ui| self.entries(ui, sound));
            });
        });
    }

    fn top(&mut self, ui: &mut Ui, sound: &Sound) {
        let mut field = |text: &mut String, hint: &str, width: f32| {
            let field = egui::TextEdit::singleline(text)
                .vertical_align(egui::Align::Center)
                .hint_text(hint)
                .char_limit(60);
            ui.add_sized(vec2(width, 22.0), field);
        };
        field(&mut self.search, "Search", 160.0);
        field(&mut self.name, "Name of your sound", 180.0);
        field(&mut self.category, "Category", 110.0);
        let place = self
            .folder
            .as_ref()
            .map(|f| f.place(&self.category, &self.name));
        let Some(file) = place else {
            ui.label("There is no folder for presets on this computer");
            return;
        };
        let named = !self.name.trim().is_empty() && !self.category.trim().is_empty();
        let replaces = self.asked == Some((Question::Replace, file.path.clone()));
        let text = if replaces { "Replace it?" } else { "Save" };
        let save = ui.add_enabled(named, egui::Button::new(text));
        if save
            .on_hover_text("Save the sound with this name")
            .clicked()
        {
            if replaces || !file.path.exists() {
                self.asked = None;
                self.save(sound.params, sound.shared, file);
            } else {
                self.asked = Some((Question::Replace, file.path));
            }
        }
        if let Some(Source::File(path)) = self.current.clone() {
            let sure = self.asked == Some((Question::Delete, path.clone()));
            let text = if sure { "Really delete?" } else { "Delete" };
            let delete = ui
                .button(text)
                .on_hover_text("Delete the file of this preset");
            if delete.clicked() {
                if sure {
                    let result = std::fs::remove_file(&path);
                    self.message = result.err().map(|e| format!("Could not be deleted: {e}"));
                    (self.asked, self.current) = (None, None);
                    self.list();
                } else {
                    self.asked = Some((Question::Delete, path));
                }
            }
        }
        if let Some(message) = &self.message {
            let text = RichText::new(message).font(theme::small_font());
            ui.add(egui::Label::new(text).truncate());
        }
    }

    fn groups(&mut self, ui: &mut Ui) {
        let mut categories: Vec<String> = Vec::new();
        for entry in &self.entries {
            if !categories.contains(&entry.category) {
                categories.push(entry.category.clone());
            }
        }
        egui::ScrollArea::vertical()
            .id_salt("groups")
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                let fixed = [
                    (Group::All, "All".to_owned()),
                    (Group::Favourites, "★ Favourites".to_owned()),
                    (Group::Own, "My presets".to_owned()),
                ];
                let categories = categories
                    .into_iter()
                    .map(|c| (Group::Category(c.clone()), c));
                for (group, name) in fixed.into_iter().chain(categories) {
                    if ui.selectable_label(self.group == group, name).clicked() {
                        self.group = group;
                    }
                }
            });
    }

    fn entries(&mut self, ui: &mut Ui, sound: &Sound) {
        let shown = self.shown();
        if shown.is_empty() {
            ui.label(match self.group {
                Group::Favourites => "Click the star beside a preset to find it here",
                Group::Own => "Type a name above and click Save: your sounds are here then",
                _ => "Nothing found",
            });
            return;
        }
        let gap = 6.0;
        ui.spacing_mut().item_spacing = vec2(gap, 2.0);
        let width = (ui.available_width() - 14.0) / COLUMNS as f32 - gap;
        // Down first, as in a list that is folded.
        let rows = shown.len().div_ceil(COLUMNS);
        egui::ScrollArea::vertical()
            .id_salt("presets")
            .auto_shrink([false, false])
            .show_rows(ui, ROW, rows, |ui, visible| {
                for row in visible {
                    ui.horizontal(|ui| {
                        for entry in (0..COLUMNS).filter_map(|c| shown.get(c * rows + row)) {
                            self.entry(ui, sound, entry, width);
                        }
                    });
                }
            });
    }

    fn entry(&mut self, ui: &mut Ui, sound: &Sound, entry: &Entry, width: f32) {
        let (rect, response) = ui.allocate_exact_size(vec2(width, ROW), Sense::click());
        let star = rect.left_center() + vec2(11.0, 0.0);
        let on_star = |place: egui::Pos2| place.x < rect.left() + 22.0;
        let favourite = self.favourites.contains(&entry.key());
        let current = self.current.as_ref() == Some(&entry.source);
        let fill = match (current, response.hovered()) {
            (true, _) => theme::faded(theme::ACCENT_MAIN, 0.35),
            (_, true) => theme::LINE,
            _ => theme::WELL,
        };
        let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
        painter.rect_filled(rect, 4.0, fill);
        let (sign, color) = if favourite {
            ("★", theme::ACCENT_LFO)
        } else {
            ("☆", theme::TEXT_DIM)
        };
        painter.text(
            star,
            Align2::CENTER_CENTER,
            sign,
            theme::title_font(),
            color,
        );
        let font = egui::FontId::proportional(13.0);
        let text: Color32 = theme::TEXT;
        let place = rect.left_center() + vec2(24.0, 0.0);
        painter.text(place, Align2::LEFT_CENTER, &entry.name, font, text);
        if response.clicked() {
            let mouse = response.interact_pointer_pos();
            if mouse.is_some_and(on_star) {
                self.star(entry);
            } else {
                self.load(sound.params, sound.shared, entry);
            }
        }
        let own = matches!(entry.source, Source::File(_));
        let kind = if own {
            "own preset"
        } else {
            "comes with Soundify"
        };
        response.on_hover_text(format!("{} ({}, {kind})", entry.name, entry.category));
    }

    fn star(&mut self, entry: &Entry) {
        match self
            .folder
            .as_ref()
            .map(|f| f.toggle_favourite(&entry.key()))
        {
            Some(Ok(all)) => self.favourites = all,
            Some(Err(e)) => self.message = Some(format!("Favourites could not be saved: {e}")),
            None => {}
        }
    }
}

fn in_words(wildness: f32) -> &'static str {
    match wildness {
        w if w < 0.15 => "almost the same as now",
        w if w <= 0.3 => "a little different from now",
        w if w < 0.65 => "some parts are new",
        w if w < 1.0 => "most parts are new",
        _ => "completely new",
    }
}

/// A number that nobody can foresee.
fn by_chance() -> u32 {
    let time = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    let time = time.unwrap_or_default();
    // The last digits of a clock can always be the same.
    let mixed = (time.as_micros() as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 32;
    mixed as u32 % RANDOM_SOUNDS
}

#[cfg(test)]
mod tests {
    use super::*;
    use soundify_model::{ParamId, ParamStore};

    fn setup() -> (Presets, ParamStore, SharedState, PathBuf) {
        static COUNT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let name = format!("soundify-panel-{}-{n}", std::process::id());
        let root = std::env::temp_dir().join(name);
        let mut presets = Presets::new(true);
        presets.use_folder(Some(PresetFolder::at(&root)));
        presets.list();
        (presets, ParamStore::default(), SharedState::default(), root)
    }

    #[test]
    fn a_saved_sound_is_found_loaded_and_can_be_left_again() {
        let (mut presets, params, shared, root) = setup();
        params.change(ParamId::MASTER, 0.2);
        let place = presets.folder.as_ref().unwrap().place("Test", "Quiet");
        presets.save(&params, &shared, place);
        assert_eq!(shared.preset_name(), "Quiet");
        params.change(ParamId::MASTER, 0.9);
        presets.search = "qui TEST".into();
        let found = presets.shown();
        assert_eq!(found.len(), 1);
        presets.load(&params, &shared, &found[0]);
        assert_eq!(params.get(ParamId::MASTER), 0.2);
        presets.star(&found[0]);
        presets.group = Group::Favourites;
        presets.list();
        assert_eq!(presets.shown(), found);
        presets.history.undo(&params, &shared);
        assert_eq!(params.get(ParamId::MASTER), 0.9);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_turn_of_a_midi_control_is_one_step() {
        let (mut presets, params, shared, _) = setup();
        let shared = std::sync::Arc::new(shared);
        let mut keyboard = soundify_model::MidiSource::new(shared.clone());
        let (ctx, start) = (egui::Context::default(), params.get(ParamId::MASTER));
        let mut time = 0.0;
        let mut picture = |presets: &mut Presets| {
            time += 1.0 / 60.0;
            let input = egui::RawInput {
                time: Some(time),
                // The user plays on the computer keys meanwhile.
                events: vec![egui::Event::Key {
                    key: Key::A,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                }],
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| presets.watch(ui, &params, &shared));
            });
        };
        picture(&mut presets);
        shared.midi_knobs().wait_for(Some(ParamId::MASTER));
        for value in 0..100 {
            let (id, position) = keyboard.receive(&[0xB0, 74, value]).unwrap();
            params.change(id, position);
            picture(&mut presets);
        }
        for _ in 0..60 {
            picture(&mut presets);
        }
        presets.history.undo(&params, &shared);
        assert_eq!(params.get(ParamId::MASTER), start);
        assert!(!presets.history.can_undo());
    }

    #[test]
    fn a_click_that_changes_something_is_a_step() {
        let (mut presets, params, shared, _) = setup();
        let ctx = egui::Context::default();
        let at = egui::pos2(20.0, 20.0);
        let button = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        let moved = egui::Event::PointerMoved(at);
        let pictures = [
            vec![],
            vec![moved],
            vec![button(true)],
            vec![button(false)],
            vec![],
        ];
        for events in pictures {
            let input = egui::RawInput {
                events,
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    presets.watch(ui, &params, &shared);
                    let button = egui::Button::new("x").min_size(vec2(60.0, 60.0));
                    if ui.add(button).clicked() {
                        params.change(ParamId::MASTER, 0.1);
                    }
                });
            });
        }
        assert_eq!(params.get(ParamId::MASTER), 0.1);
        assert!(presets.history.can_undo());
    }

    #[test]
    fn a_sound_by_chance_can_be_undone() {
        let (mut presets, params, shared, _) = setup();
        params.change(ParamId::MASTER, 0.2);
        presets.roll(&params, &shared, 7);
        assert_eq!(shared.preset_name(), "Random 7");
        assert_eq!(presets.name, "Random 7");
        presets.history.undo(&params, &shared);
        assert_eq!(params.get(ParamId::MASTER), 0.2);
        assert_eq!(shared.preset_name(), "");
    }

    #[test]
    fn a_tamer_roll_keeps_the_sound_and_the_choice_is_remembered() {
        let (mut presets, params, shared, root) = setup();
        presets.roll(&params, &shared, 7);
        let knobs = || ParamId::all().map(|id| params.get(id)).collect::<Vec<_>>();
        let before = knobs();
        presets.wildness = 0.2;
        presets.roll(&params, &shared, 8);
        assert_eq!(
            shared.preset_name(),
            "Random 7",
            "still the same one, changed"
        );
        assert_ne!(knobs(), before);
        presets.history.undo(&params, &shared);
        assert_eq!(knobs(), before);

        presets.keep_wildness();
        let mut next_time = Presets::new(true);
        next_time.use_folder(Some(PresetFolder::at(&root)));
        assert_eq!(next_time.wildness, 0.2);
        std::fs::write(root.join("random_wildness.txt"), "900").unwrap();
        next_time.use_folder(Some(PresetFolder::at(&root)));
        assert_eq!(next_time.wildness, 1.0, "nonsense");
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn next_and_previous_go_round() {
        let (mut presets, params, shared, root) = setup();
        for name in ["a", "b", "c"] {
            let place = presets.folder.as_ref().unwrap().place("Test", name);
            presets.save(&params, &shared, place);
        }
        presets.group = Group::Own;
        presets.current = None;
        let mut names = String::new();
        for way in [1, 1, 1, 1, -1, -1] {
            presets.go(&params, &shared, way);
            names += &shared.preset_name();
        }
        assert_eq!(names, "abcacb");
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn two_sounds_can_be_compared() {
        let (mut presets, params, shared, _) = setup();
        params.change(ParamId::MASTER, 0.2);
        presets.change_side(&params, &shared);
        assert_eq!(params.get(ParamId::MASTER), 0.2);
        params.change(ParamId::MASTER, 0.7);
        presets.change_side(&params, &shared);
        assert_eq!(params.get(ParamId::MASTER), 0.2);
        presets.change_side(&params, &shared);
        assert_eq!(params.get(ParamId::MASTER), 0.7);
    }

    #[test]
    fn the_own_sound_comes_back_after_the_book() {
        let (mut presets, params, shared, root) = setup();
        let sound = Sound {
            params: &params,
            shared: &shared,
            assignments: &[],
        };
        let lesson = |name| soundify_model::sound_from_text(name, "master -20 dB").0;
        for (name, level) in [("One", 0.2), ("Two", 0.3)] {
            params.change(ParamId::MASTER, level);
            let place = presets.folder.as_ref().unwrap().place("Test", name);
            presets.save(&params, &shared, place);
        }
        let entries = presets.entries.clone();
        let entry = |name| entries.iter().find(|e| e.name == name).unwrap().clone();
        // Another own sound between two lessons is the one that counts, with its changes.
        presets.load(&params, &shared, &entry("One"));
        presets.start_lesson(&sound, &lesson("Lesson 1"));
        presets.start_lesson(&sound, &lesson("Lesson 2"));
        assert!(presets.in_lesson(&shared));
        presets.load(&params, &shared, &entry("Two"));
        assert!(!presets.in_lesson(&shared));
        // As the next picture does.
        presets.history.watch(&params, &shared, false);
        presets.fresh = false;
        presets.loaded = Some(Snapshot::take(&params, &shared));
        params.change(ParamId::MASTER, 0.4);
        presets.start_lesson(&sound, &lesson("Lesson 1"));
        presets.end_lesson(&sound);
        assert_eq!(shared.preset_name(), "Two");
        assert_eq!(params.get(ParamId::MASTER), 0.4);
        assert_eq!(presets.current, Some(entry("Two").source));
        assert!(presets.is_changed(&params, &shared));
        assert!(!presets.in_lesson(&shared));
        std::fs::remove_dir_all(&root).unwrap();
    }
}
