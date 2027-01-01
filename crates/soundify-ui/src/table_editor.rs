//! Choosing an oscillator's wavetable, and the window for importing and drawing own ones.

use std::ops::RangeInclusive;
use std::sync::Arc;

use egui::{pos2, vec2, Color32, Context, DragValue, Pos2, Rect, RichText, Sense, Shape, Stroke};
use egui::{Ui, Vec2};
use soundify_dsp::{cycle_of, spectrum_of, Spectrum, Wavetable, SUB_SHAPES};
use soundify_files::{
    choose_and_read, choose_and_write, Pending, WavError, WavSound, LONGEST_CYCLE,
};
use soundify_model::{
    draw_line, set_harmonic, Choice, Formula, FrameTool, Morph, OscParam, Oscillator, OwnTable,
    ParamAccess, ParamId, SharedState, FRAME_LEN, MAX_FORMULA, MAX_FRAMES,
};

use crate::theme;
use crate::wave_view::{curve, fill};

const WIDTH: f32 = 640.0;
const DRAWING: Vec2 = vec2(WIDTH, 190.0);
const HARMONICS: Vec2 = vec2(WIDTH, 100.0);
const FRAMES: Vec2 = vec2(WIDTH, 34.0);
const WIDEST_FRAME: f32 = 60.0;
/// Harmonics with a bar. The higher ones keep their level.
const BARS: usize = 64;
/// Formulas to start from.
const FORMULAS: [(&str, &str); 9] = [
    ("Sine to square", "tanh((1 + 30 * y^2) * sin(w))"),
    ("Bent saw", "1 - 2 * x^(1 + 6 * y)"),
    ("Pulse width", "(x > 0.5 - 0.45 * y) * 2 - 1"),
    ("FM", "sin(w + 6 * y * sin(2 * w))"),
    ("Harmonics one by one", "sin(w * (1 + floor(15 * y)))"),
    ("Sync", "sin(w * (1 + 7 * y)) * (1 - x)"),
    ("Fold what is there", "sin(s * pi / 2 * (1 + 5 * y))"),
    (
        "Crush what is there",
        "round(s * (12 - 10 * y)) / (12 - 10 * y)",
    ),
    ("Add noise", "s * (1 - y / 2) + noise * y / 2"),
];
/// Numbers of frames that a table can be filled up to.
const FILL: [usize; 4] = [8, 16, 32, 64];

/// Edits that can be undone.
const UNDO_STEPS: usize = 30;

/// Mouse movement that has not ended yet. It is heard when the button is released.
struct Drag {
    /// The frame it began on. A DAW can move WT POS meanwhile.
    frame: usize,
    /// Where the mouse was in the last picture.
    last: (f32, f32),
    edit: Edit,
}

enum Edit {
    Cycle(Vec<f32>),
    Harmonics(Spectrum),
}

/// Wavetable menu and editor window of one oscillator.
pub struct TableEditor {
    oscillator: Oscillator,
    open: bool,
    drag: Option<Drag>,
    /// First and last frame that were chosen together. Without them, the one that is heard.
    chosen: Option<(usize, usize)>,
    formula: String,
    /// What is wrong with the formula.
    mistake: Option<String>,
    /// The table that the steps below belong to.
    seen: Option<Arc<OwnTable>>,
    undo: Vec<Arc<OwnTable>>,
    redo: Vec<Arc<OwnTable>>,
    /// The file the table was imported from, to cut it differently.
    recording: Option<WavSound>,
    reading: Option<Pending<Result<WavSound, WavError>>>,
    writing: Option<Pending<Result<(), WavError>>>,
    problem: Option<String>,
}

impl std::fmt::Debug for TableEditor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TableEditor")
            .field("oscillator", &self.oscillator)
            .field("open", &self.open)
            .finish_non_exhaustive()
    }
}

/// What the parts of the window need.
struct Access<'a> {
    params: &'a dyn ParamAccess,
    shared: &'a SharedState,
    library: &'a [Wavetable],
}

impl TableEditor {
    /// A closed window.
    pub fn new(oscillator: Oscillator) -> Self {
        Self {
            oscillator,
            open: false,
            drag: None,
            chosen: None,
            formula: FORMULAS[0].1.to_owned(),
            mistake: None,
            seen: None,
            undo: Vec::new(),
            redo: Vec::new(),
            recording: None,
            reading: None,
            writing: None,
            problem: None,
        }
    }

    /// The oscillator it belongs to.
    pub fn oscillator(&self) -> Oscillator {
        self.oscillator
    }

    fn id(&self, param: OscParam) -> ParamId {
        ParamId::osc(self.oscillator, param)
    }

    fn table(&self, shared: &SharedState) -> Option<Arc<OwnTable>> {
        shared.own_tables().get(self.oscillator as usize)
    }

    /// Menu with all wavetables, and the button that opens the window.
    pub fn choose_table(
        &mut self,
        ui: &mut Ui,
        params: &dyn ParamAccess,
        shared: &SharedState,
        library: &[Wavetable],
    ) {
        let access = &Access {
            params,
            shared,
            library,
        };
        let choice = Choice::table(self.oscillator);
        let own_id = self.id(OscParam::OwnTable);
        let built_in = choice.get(|id| params.get(id));
        let own = self.table(shared);
        let plays_own = own.is_some() && params.get(own_id) >= 0.5;
        let name = |i: usize| library.get(i).map_or("?", |t| t.name());
        let current = match &own {
            Some(own) if plays_own => own.name(),
            _ => name(built_in),
        };
        let problem = shared.own_tables().problem(self.oscillator as usize);
        let edit = match &problem {
            None => ui
                .button("Edit")
                .on_hover_text("Draw the waveform, change its harmonics or import a sound file"),
            Some(problem) => ui
                .button(RichText::new("Edit").color(theme::WARNING))
                .on_hover_text(problem.to_string()),
        };
        if edit.clicked() {
            // Neither an own table nor a saved one that could not be read may be replaced by
            // accident.
            if own.is_some() {
                if !plays_own {
                    params.change(own_id, 1.0);
                }
                self.open = true;
            } else if problem.is_none() {
                self.edit_copy(access, built_in);
            } else {
                self.open = true;
            }
        }
        // The list from here on goes from right to left.
        let count = library.len().max(1);
        for (arrow, hint, further) in [
            ("⏵", "Next wavetable", 1),
            ("⏴", "Wavetable before", count - 1),
        ] {
            let button = egui::Button::new(arrow).min_size(vec2(16.0, 0.0));
            if ui.add(button).on_hover_text(hint).clicked() {
                choice.set(params, (built_in + further) % count);
                if plays_own {
                    params.change(own_id, 0.0);
                }
            }
        }
        egui::ComboBox::from_id_salt(own_id)
            .width(96.0)
            .height(420.0)
            .truncate()
            .selected_text(current)
            .show_ui(ui, |ui| {
                for i in 0..library.len() {
                    let chosen = !plays_own && i == built_in;
                    if ui.selectable_label(chosen, name(i)).clicked() {
                        choice.set(params, i);
                        if plays_own {
                            params.change(own_id, 0.0);
                        }
                    }
                }
                ui.separator();
                if let Some(own) = &own {
                    if ui.selectable_label(plays_own, own.name()).clicked() && !plays_own {
                        params.change(own_id, 1.0);
                    }
                }
                if ui.selectable_label(false, "Import sound…").clicked() {
                    self.import();
                }
                if ui.selectable_label(false, "New wavetable").clicked() {
                    self.start_new(access);
                }
                let copy = format!("Edit a copy of {}", name(built_in));
                if ui.selectable_label(false, copy).clicked() {
                    self.edit_copy(access, built_in);
                }
            });
    }

    /// Makes a copy of a built-in table the own one.
    fn edit_copy(&mut self, access: &Access, built_in: usize) {
        self.recording = None;
        self.chosen = None;
        self.replace(access, copy_of(access.library.get(built_in)));
        self.open = true;
    }

    fn import(&mut self) {
        if self.reading.is_none() {
            self.problem = None;
            self.reading = Some(choose_and_read());
        }
    }

    fn start_new(&mut self, access: &Access) {
        self.recording = None;
        self.chosen = None;
        let sine = shape(access.library, 0);
        self.replace(access, OwnTable::new("My wavetable", &[sine]));
        self.open = true;
    }

    /// Plays `table` from now on. The one before can be brought back with undo.
    fn replace(&mut self, access: &Access, table: OwnTable) {
        if let Some(old) = self.table(access.shared) {
            if *old == table {
                return;
            }
            if self.undo.len() == UNDO_STEPS {
                self.undo.remove(0);
            }
            self.undo.push(old);
        }
        self.redo.clear();
        self.play(access, Arc::new(table));
    }

    fn play(&mut self, access: &Access, table: Arc<OwnTable>) {
        soundify_profiling::zone!("Change wavetable");
        self.seen = Some(table.clone());
        let own_tables = access.shared.own_tables();
        own_tables.set(self.oscillator as usize, Some(table));
        // Also if it is on already: so the DAW notices that the project has changed.
        access.params.change(self.id(OscParam::OwnTable), 1.0);
    }

    /// Goes a step back, or forward again.
    fn step(&mut self, access: &Access, back: bool) {
        let (from, to) = if back {
            (&mut self.undo, &mut self.redo)
        } else {
            (&mut self.redo, &mut self.undo)
        };
        let Some(table) = from.pop() else {
            return;
        };
        to.extend(self.seen.clone());
        self.recording = None;
        self.play(access, table);
    }

    /// Notices when the DAW has loaded another sound: the steps and the file belong to the
    /// table before and must not get into the new one.
    fn follow(&mut self, shared: &SharedState) {
        let now = self.table(shared);
        if self.seen.as_ref().map(Arc::as_ptr) != now.as_ref().map(Arc::as_ptr) {
            self.undo.clear();
            self.redo.clear();
            self.recording = None;
            self.drag = None;
            self.chosen = None;
            self.seen = now;
        }
    }

    /// Takes chosen files in and draws the window if it is open.
    pub fn show(
        &mut self,
        ctx: &Context,
        params: &dyn ParamAccess,
        shared: &SharedState,
        library: &[Wavetable],
    ) {
        let access = &Access {
            params,
            shared,
            library,
        };
        self.follow(shared);
        self.take_files(ctx, access);
        if !self.open {
            self.drag = None;
            return;
        }
        let (name, accent) = match self.oscillator {
            Oscillator::A => ("OSC A – own wavetable", theme::ACCENT_A),
            Oscillator::B => ("OSC B – own wavetable", theme::ACCENT_B),
            Oscillator::C => ("OSC C – own wavetable", theme::ACCENT_C),
        };
        let mut open = true;
        egui::Window::new(name)
            .open(&mut open)
            .default_pos(pos2(130.0, 90.0))
            .resizable(false)
            .collapsible(false)
            .show(ctx, |ui| {
                ui.set_width(WIDTH);
                self.window(ui, access, accent);
            });
        self.open = open;
    }

    fn take_files(&mut self, ctx: &Context, access: &Access) {
        if let Some(reading) = self.reading.take_if(|r| r.is_done()) {
            match reading.finish() {
                Some(Ok(sound)) => {
                    self.chosen = None;
                    self.replace(access, cut(&sound));
                    self.recording = Some(sound);
                    self.open = true;
                }
                Some(Err(e)) => self.report(&e),
                None => {}
            }
        }
        if let Some(writing) = self.writing.take_if(|w| w.is_done()) {
            if let Some(Err(e)) = writing.finish() {
                self.report(&e);
            }
        }
        if self.reading.is_some() || self.writing.is_some() {
            ctx.request_repaint();
        }
    }

    fn report(&mut self, problem: &WavError) {
        self.problem = Some(problem.to_string());
        self.open = true;
    }

    fn window(&mut self, ui: &mut Ui, access: &Access, accent: Color32) {
        let table = self.table(access.shared);
        if let Some(table) = &table {
            ui.add(egui::Label::new(RichText::new(table.name()).strong()).truncate());
        }
        ui.horizontal(|ui| self.buttons(ui, access, table.as_deref()));
        if let Some(problem) = &self.problem {
            ui.colored_label(theme::WARNING, problem);
        }
        let Some(table) = table else {
            let which = self.oscillator as usize;
            if let Some(problem) = access.shared.own_tables().problem(which) {
                let text = format!("{problem}. It stays in the project until you make a new one.");
                ui.colored_label(theme::WARNING, text);
            }
            ui.label("Import a sound file or start with a new wavetable.");
            return;
        };
        let last = table.frames().len() - 1;
        let position = access.params.get(self.id(OscParam::Position));
        let index = match &self.drag {
            Some(drag) => drag.frame.min(last),
            None => ((position * last as f32).round() as usize).min(last),
        };

        self.shape_buttons(ui, access, &table, index);
        self.drawing(ui, access, &table, index, accent);
        caption(
            ui,
            "Harmonics: drag the bars; the leftmost is the pitch you play",
        );
        self.harmonics(ui, access, &table, index, accent);
        // Undo can have taken some of them away.
        let range = match self.chosen {
            Some((a, b)) => a.min(b).min(last)..=a.max(b).min(last),
            None => index..=index,
        };
        ui.horizontal(|ui| {
            let (first, end) = (range.start() + 1, range.end() + 1);
            let which = if first == end {
                format!("Frame {first} of {}", last + 1)
            } else {
                format!("Frames {first} to {end} of {}", last + 1)
            };
            caption(ui, &which);
            let room = table.frames().len() < MAX_FRAMES;
            let add = ui.add_enabled(room, egui::Button::new("Add copy").small());
            let hint = "WT POS moves through the frames and blends between them";
            if add.on_hover_text(hint).clicked() {
                self.chosen = None;
                self.replace(access, table.with_copy_of(index));
                self.go_to(access, index + 1, last + 1);
            }
            let remove = ui.add_enabled(last > 0, egui::Button::new("Remove").small());
            if remove.clicked() {
                self.chosen = None;
                let table = table.without_range(range.clone());
                let last = table.frames().len() - 1;
                self.replace(access, table);
                self.go_to(access, index.min(last), last);
            }
            self.frame_tools(ui, access, &table, &range);
        });
        if let Some(place) = frame_strip(ui, &table, index, &range, accent) {
            if ui.input(|i| i.modifiers.shift) {
                let from = self.chosen.map_or(index, |(from, _)| from);
                self.chosen = (from != place).then_some((from, place));
            } else {
                self.chosen = None;
                if place != index {
                    self.go_to(access, place, last);
                }
            }
        }
        self.formula_line(ui, access, &table, &range);
    }

    /// What can be done with the chosen frames.
    fn frame_tools(
        &mut self,
        ui: &mut Ui,
        access: &Access,
        table: &OwnTable,
        range: &RangeInclusive<usize>,
    ) {
        let last = table.frames().len() - 1;
        let all = ui.add_enabled(last > 0, egui::Button::new("Choose all").small());
        let hint = "Shift + click below chooses several frames";
        if all.on_hover_text(hint).clicked() {
            self.chosen = Some((0, last));
        }
        for (arrow, hint, forward, possible) in [
            ("⏴", "Move one place back", false, *range.start() > 0),
            ("⏵", "Move one place on", true, *range.end() < last),
        ] {
            let button = ui.add_enabled(possible, egui::Button::new(arrow).small());
            if button.on_hover_text(hint).clicked() {
                self.move_frames(access, table, range, forward);
            }
        }
        ui.menu_button("Change", |ui| {
            for (tool, name, hint) in FrameTool::ALL {
                if ui.button(name).on_hover_text(hint).clicked() {
                    self.replace(access, table.with_tool(range.clone(), tool));
                    ui.close_menu();
                }
            }
        });
        let ways = [
            (Morph::Spectral, "harmonics move"),
            (Morph::Crossfade, "fade over"),
        ];
        ui.menu_button("Morph", |ui| {
            let several = range.end() - range.start() > 1;
            for (morph, way) in ways {
                let text = format!("From the first to the last chosen: {way}");
                let button = ui.add_enabled(several, egui::Button::new(text));
                let button = button.on_disabled_hover_text("Choose three or more frames first");
                if button.clicked() {
                    self.replace(access, table.with_blend(range.clone(), morph));
                    ui.close_menu();
                }
            }
            ui.separator();
            for (morph, way) in ways {
                for count in FILL.into_iter().filter(|c| *c > last + 1) {
                    let text = format!("Fill up to {count} frames: {way}");
                    if ui.button(text).clicked() {
                        self.chosen = None;
                        self.replace(access, table.filled_up(count, morph));
                        ui.close_menu();
                    }
                }
            }
        });
    }

    /// Moves frames one place further. They stay chosen. Only where there is room.
    fn move_frames(
        &mut self,
        access: &Access,
        table: &OwnTable,
        range: &RangeInclusive<usize>,
        forward: bool,
    ) {
        self.replace(access, table.with_moved(range.clone(), forward));
        let (first, end) = if forward {
            (range.start() + 1, range.end() + 1)
        } else {
            (range.start() - 1, range.end() - 1)
        };
        self.chosen = (first != end).then_some((first, end));
        if first == end {
            self.go_to(access, first, table.frames().len() - 1);
        }
    }

    /// The formula that draws the chosen frames.
    fn formula_line(
        &mut self,
        ui: &mut Ui,
        access: &Access,
        table: &OwnTable,
        range: &RangeInclusive<usize>,
    ) {
        let hint = "x: place in the cycle, 0 to 1; w: the same as an angle\n\
            y: from the first chosen frame (0) to the last (1)\n\
            s: the waveform that is there now; noise: chance\n\
            + - * / % ^ < > ( ) pi e\n\
            sin cos tan asin atan tanh abs sign sqrt exp log floor round fract\n\
            min(a, b) max(a, b) pow(a, b)";
        ui.horizontal(|ui| {
            caption(ui, "Formula");
            let field = egui::TextEdit::singleline(&mut self.formula)
                .id(egui::Id::new(("formula", self.oscillator as usize)))
                .char_limit(MAX_FORMULA)
                .desired_width(380.0);
            let field = ui.add(field).on_hover_text(hint);
            if field.changed() {
                self.mistake = None;
            }
            let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if ui.button("Draw").on_hover_text(hint).clicked() || enter {
                match Formula::read(&self.formula) {
                    Ok(formula) => {
                        self.mistake = None;
                        self.replace(access, table.with_formula(range.clone(), &formula));
                    }
                    Err(mistake) => self.mistake = Some(mistake),
                }
            }
            ui.menu_button("Examples", |ui| {
                for (name, formula) in FORMULAS {
                    if ui.button(name).on_hover_text(formula).clicked() {
                        formula.clone_into(&mut self.formula);
                        self.mistake = None;
                        ui.close_menu();
                    }
                }
            });
        });
        let one = range.start() == range.end();
        match &self.mistake {
            Some(mistake) => {
                ui.colored_label(theme::WARNING, format!("Formula: {mistake}"));
            }
            None if one && table.frames().len() > 1 => {
                caption(ui, "Draws one frame. Choose all for a formula with y.");
            }
            None if one => caption(ui, "For a formula with y, first fill up with Morph."),
            None => caption(ui, "Draws all chosen frames."),
        }
    }

    fn buttons(&mut self, ui: &mut Ui, access: &Access, table: Option<&OwnTable>) {
        if ui.button("Import sound…").clicked() {
            self.import();
        }
        if ui.button("New").clicked() {
            self.start_new(access);
        }
        let Some(table) = table else {
            return;
        };
        if ui.button("Save as WAV…").clicked() && self.writing.is_none() {
            self.problem = None;
            self.writing = Some(choose_and_write(table.name(), table.frames().concat()));
        }
        for (name, back) in [("Undo", true), ("Redo", false)] {
            let steps = if back { &self.undo } else { &self.redo };
            let button = ui.add_enabled(!steps.is_empty(), egui::Button::new(name));
            if button.clicked() {
                self.step(access, back);
            }
        }
        self.cycle_length(ui, access);
    }

    /// For imported files: how many samples make one cycle.
    fn cycle_length(&mut self, ui: &mut Ui, access: &Access) {
        let Some(sound) = &mut self.recording else {
            return;
        };
        ui.add_space(12.0);
        ui.label("Samples per cycle");
        let longest = sound.samples.len().clamp(2, LONGEST_CYCLE);
        let field = DragValue::new(&mut sound.cycle_len).range(2..=longest);
        let field = ui
            .add(field.update_while_editing(false))
            .on_hover_text("Where the file is cut into frames. Most wavetable files use 2048.");
        // Not during the drag: cutting takes some milliseconds.
        if field.drag_stopped() || field.changed() && !field.dragged() {
            let table = cut(sound);
            self.replace(access, table);
        }
    }

    fn shape_buttons(&mut self, ui: &mut Ui, access: &Access, table: &OwnTable, index: usize) {
        ui.horizontal(|ui| {
            caption(ui, "Draw with the mouse, or start from");
            for (i, name) in SUB_SHAPES.iter().enumerate() {
                if ui.small_button(*name).clicked() {
                    let cycle = shape(access.library, i);
                    self.replace(access, table.with_frame(index, &cycle));
                }
            }
        });
    }

    /// The waveform, to be drawn with the mouse.
    fn drawing(
        &mut self,
        ui: &mut Ui,
        access: &Access,
        table: &OwnTable,
        index: usize,
        accent: Color32,
    ) {
        let (rect, response) = ui.allocate_exact_size(DRAWING, Sense::click_and_drag());
        let area = rect.shrink2(vec2(0.0, 6.0));
        if let Some((x, height)) = pointer_in(ui, &response, area) {
            let now = (x, 2.0 * height - 1.0);
            let (mut cycle, last) = match self.drag.take() {
                Some(Drag {
                    edit: Edit::Cycle(cycle),
                    last,
                    ..
                }) => (cycle, last),
                _ => (table.frames()[index].clone(), now),
            };
            draw_line(&mut cycle, last, now);
            self.drag = Some(Drag {
                frame: index,
                last: now,
                edit: Edit::Cycle(cycle),
            });
        } else if let Some(Edit::Cycle(cycle)) = self.end_drag(|e| matches!(e, Edit::Cycle(_))) {
            self.replace(access, table.with_frame(index, &cycle));
            self.paint_cycle(ui, rect, area, &cycle, accent);
            return;
        }
        match self.drag.as_ref().map(|d| &d.edit) {
            Some(Edit::Cycle(cycle)) => self.paint_cycle(ui, rect, area, cycle, accent),
            Some(Edit::Harmonics(spectrum)) => {
                let cycle = cycle_of(spectrum, FRAME_LEN);
                self.paint_cycle(ui, rect, area, &cycle, accent);
            }
            None => self.paint_cycle(ui, rect, area, &table.frames()[index], accent),
        }
    }

    /// Takes the running edit if it is of the given kind.
    fn end_drag(&mut self, kind: impl Fn(&Edit) -> bool) -> Option<Edit> {
        self.drag.take_if(|d| kind(&d.edit)).map(|d| d.edit)
    }

    fn paint_cycle(&self, ui: &Ui, rect: Rect, area: Rect, cycle: &[f32], accent: Color32) {
        /// One point of the curve stands for this many samples.
        const STEP: usize = 4;
        let painter = ui.painter().with_clip_rect(rect);
        painter.rect_filled(rect, 4.0, theme::WELL);
        let line = Stroke::new(1.0_f32, theme::LINE);
        painter.hline(area.x_range(), area.center().y, line);
        for quarter in 1..4 {
            let x = area.left() + area.width() * quarter as f32 / 4.0;
            painter.vline(x, area.y_range(), line);
        }
        let shown: Vec<f32> = cycle.iter().step_by(STEP).copied().collect();
        let points = curve(&shown, area);
        painter.add(fill(&points, area.center().y, theme::faded(accent, 0.2)));
        painter.add(Shape::line(points, Stroke::new(2.0_f32, accent)));
    }

    /// Bars for the first harmonics.
    fn harmonics(
        &mut self,
        ui: &mut Ui,
        access: &Access,
        table: &OwnTable,
        index: usize,
        accent: Color32,
    ) {
        let (rect, response) = ui.allocate_exact_size(HARMONICS, Sense::click_and_drag());
        let area = rect.shrink2(vec2(2.0, 4.0));
        if let Some(now) = pointer_in(ui, &response, area) {
            let (mut spectrum, last) = match self.drag.take() {
                Some(Drag {
                    edit: Edit::Harmonics(spectrum),
                    last,
                    ..
                }) => (spectrum, last),
                _ => (spectrum_of(&table.frames()[index]), now),
            };
            // All bars the mouse has passed since the last picture.
            let bar = |x: f32| ((x * BARS as f32) as usize).min(BARS - 1);
            let (from, to) = (bar(last.0).min(bar(now.0)), bar(last.0).max(bar(now.0)));
            for i in from..=to {
                set_harmonic(&mut spectrum, i, level_at(now.1));
            }
            self.drag = Some(Drag {
                frame: index,
                last: now,
                edit: Edit::Harmonics(spectrum),
            });
        } else if let Some(Edit::Harmonics(spectrum)) =
            self.end_drag(|e| matches!(e, Edit::Harmonics(_)))
        {
            let cycle = cycle_of(&spectrum, FRAME_LEN);
            self.replace(access, table.with_frame(index, &cycle));
        }
        let shown = match self.drag.as_ref().map(|d| &d.edit) {
            Some(Edit::Harmonics(spectrum)) => spectrum.clone(),
            Some(Edit::Cycle(cycle)) => spectrum_of(cycle),
            None => spectrum_of(&table.frames()[index]),
        };
        let painter = ui.painter().with_clip_rect(rect);
        painter.rect_filled(rect, 4.0, theme::WELL);
        let width = area.width() / BARS as f32;
        for (i, (sine, cosine)) in shown.iter().take(BARS).enumerate() {
            let height = height_of(sine.hypot(*cosine)) * area.height();
            let left = area.left() + i as f32 * width;
            let bar = Rect::from_min_max(
                pos2(left + 1.0, area.bottom() - height.max(1.0)),
                pos2(left + width - 1.0, area.bottom()),
            );
            painter.rect_filled(bar, 1.0, accent);
        }
    }

    /// Selects a frame by moving WT POS there, so it is also the one that is heard.
    fn go_to(&self, access: &Access, frame: usize, last: usize) {
        let position = frame as f32 / last.max(1) as f32;
        let id = self.id(OscParam::Position);
        access.params.change(id, id.spec().curve.position(position));
    }
}

/// Bars show the square root of the level, so that faint high harmonics are visible.
fn height_of(level: f32) -> f32 {
    level.sqrt().min(1.0)
}

fn level_at(height: f32) -> f32 {
    /// Below this height a bar counts as switched off.
    const OFF: f32 = 0.02;
    if height < OFF {
        0.0
    } else {
        height * height
    }
}

/// While the mouse button is held after a press inside, or at a tap: the place in `area`, 0 to 1 from the
/// left and from the bottom.
fn pointer_in(ui: &Ui, response: &egui::Response, area: Rect) -> Option<(f32, f32)> {
    // A quick tap can begin and end between two pictures.
    if !response.is_pointer_button_down_on() && !response.clicked() {
        return None;
    }
    let at: Pos2 = ui.input(|i| i.pointer.interact_pos())?;
    let place = (at - area.min) / area.size();
    Some((place.x.clamp(0.0, 1.0), 1.0 - place.y.clamp(0.0, 1.0)))
}

/// Small pictures of all frames. Returns the one under the pressed mouse.
fn frame_strip(
    ui: &mut Ui,
    table: &OwnTable,
    current: usize,
    chosen: &RangeInclusive<usize>,
    accent: Color32,
) -> Option<usize> {
    /// Points of a small picture.
    const POINTS: usize = 32;
    let (rect, response) = ui.allocate_exact_size(FRAMES, Sense::click_and_drag());
    let count = table.frames().len();
    let width = (rect.width() / count as f32).min(WIDEST_FRAME);
    let painter = ui.painter().with_clip_rect(rect);
    for (i, frame) in table.frames().iter().enumerate() {
        let corner = rect.min + vec2(i as f32 * width, 0.0);
        let cell = Rect::from_min_size(corner, vec2(width, rect.height())).shrink(1.0);
        let several = chosen.start() != chosen.end() && chosen.contains(&i);
        let ground = theme::faded(accent, if several { 0.25 } else { 0.0 });
        painter.rect_filled(cell, 2.0, theme::WELL);
        painter.rect_filled(cell, 2.0, ground);
        let color = if i == current {
            accent
        } else {
            theme::TEXT_DIM
        };
        let shown: Vec<f32> = frame.iter().step_by(FRAME_LEN / POINTS).copied().collect();
        let line = Stroke::new(1.0_f32, color);
        painter.add(Shape::line(curve(&shown, cell.shrink(1.0)), line));
        if i == current {
            painter.rect_stroke(cell, 2.0, line, egui::StrokeKind::Inside);
        }
    }
    let (x, _) = pointer_in(ui, &response, rect)?;
    Some(((x * rect.width() / width) as usize).min(count - 1))
}

fn caption(ui: &mut Ui, text: &str) {
    ui.label(
        RichText::new(text)
            .font(theme::small_font())
            .color(theme::TEXT_DIM),
    );
}

fn cut(sound: &WavSound) -> OwnTable {
    OwnTable::from_recording(&sound.name, &sound.samples, sound.cycle_len)
}

/// One of the basic shapes, which are the frames of the first built-in table.
fn shape(library: &[Wavetable], index: usize) -> Vec<f32> {
    frame_of(library.first(), index, SUB_SHAPES.len())
}

fn frame_of(table: Option<&Wavetable>, index: usize, count: usize) -> Vec<f32> {
    let mut cycle = vec![0.0; FRAME_LEN];
    if let Some(table) = table {
        table.draw_cycle(index as f32 / (count.max(2) - 1) as f32, &mut cycle);
    }
    cycle
}

/// An own table that sounds like a built-in one.
fn copy_of(table: Option<&Wavetable>) -> OwnTable {
    let count = table.map_or(1, Wavetable::frame_count);
    let frames: Vec<_> = (0..count).map(|i| frame_of(table, i, count)).collect();
    let name = table.map_or("My wavetable", Wavetable::name);
    OwnTable::new(&format!("{name} (edited)"), &frames)
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Id, Modifiers, PointerButton, RawInput};
    use soundify_dsp::factory_library;
    use soundify_model::ParamStore;

    /// Oscillator A's open window without a screen.
    struct Window {
        ctx: Context,
        editor: TableEditor,
        params: ParamStore,
        shared: SharedState,
    }

    impl Window {
        /// With a table of silent frames.
        fn with_frames(count: usize) -> Self {
            let mut w = Self {
                ctx: Context::default(),
                editor: TableEditor::new(Oscillator::A),
                params: ParamStore::default(),
                shared: SharedState::default(),
            };
            w.load(count);
            w.editor.open = true;
            // The first pictures find the sizes.
            w.picture(vec![]);
            w.picture(vec![]);
            w
        }

        /// What a DAW does when it loads a project.
        fn load(&self, frames: usize) {
            let table = OwnTable::new("loaded", &vec![vec![0.0; FRAME_LEN]; frames]);
            self.shared.own_tables().set(0, Some(Arc::new(table)));
        }

        fn picture(&mut self, events: Vec<Event>) {
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, crate::EDITOR_SIZE)),
                events,
                ..Default::default()
            };
            let library = factory_library();
            let _ = self.ctx.clone().run(input, |ctx| {
                self.editor.show(ctx, &self.params, &self.shared, &library);
            });
        }

        /// Presses in the middle of the drawing, or releases there.
        fn mouse(&mut self, pressed: bool) {
            let pos = pos2(300.0, 230.0);
            self.picture(vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ]);
            self.picture(vec![]);
        }

        fn draw(&mut self) {
            self.mouse(true);
            self.mouse(false);
        }

        fn position(&self, position: f32) {
            let id = ParamId::osc(Oscillator::A, OscParam::Position);
            self.params.set(id, position);
        }

        fn step(&mut self, back: bool) {
            let library = factory_library();
            let access = Access {
                params: &self.params,
                shared: &self.shared,
                library: &library,
            };
            self.editor.step(&access, back);
        }

        /// Which frames are not silent.
        fn drawn(&self) -> Vec<bool> {
            let table = self.shared.own_tables().get(0).unwrap();
            let drawn = |f: &Vec<f32>| f.iter().any(|s| *s != 0.0);
            table.frames().iter().map(drawn).collect()
        }
    }

    #[test]
    fn a_drawing_lands_in_the_frame_it_began_on() {
        let mut w = Window::with_frames(3);
        w.position(0.0);
        w.mouse(true);
        assert_eq!(w.drawn(), [false; 3], "heard only after the release");
        w.position(1.0);
        w.mouse(false);
        assert_eq!(w.drawn(), [true, false, false]);
    }

    #[test]
    fn edit_opens_the_own_table_instead_of_replacing_it() {
        let mut w = Window::with_frames(3);
        w.draw();
        w.editor.open = false;
        let own = ParamId::osc(Oscillator::A, OscParam::OwnTable);
        w.params.set(own, 0.0);
        let mut place = Rect::NOTHING;
        for pressed in [None, None, None, Some(true), Some(false)] {
            let pos = place.right_center() - vec2(10.0, 0.0);
            let button = pressed.map(|pressed| Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            });
            let mut events = vec![Event::PointerMoved(pos)];
            events.extend(button);
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, crate::EDITOR_SIZE)),
                events,
                ..Default::default()
            };
            let library = factory_library();
            let _ = w.ctx.clone().run(input, |ctx| {
                egui::Area::new("menu".into()).show(ctx, |ui| {
                    let menu = |ui: &mut Ui| {
                        w.editor.choose_table(ui, &w.params, &w.shared, &library);
                    };
                    // As in the oscillator, "Edit" is at the right end.
                    place = ui.horizontal(menu).response.rect;
                });
            });
            // Drawn from left to right here, the button comes first.
            place.max.x = place.min.x + 25.0;
        }
        assert!(w.editor.open);
        assert_eq!(w.params.get(own), 1.0);
        assert_eq!(w.drawn().len(), 3, "still the own table");
        assert!(w.drawn().contains(&true));
    }

    #[test]
    fn a_formula_draws_the_chosen_frames() {
        let mut w = Window::with_frames(3);
        w.editor.formula = "sin(w)".into();
        for (chosen, drawn) in [
            (None, [true, false, false]),
            (Some((9, 1)), [false, true, true]),
        ] {
            w.load(3);
            w.position(0.0);
            w.picture(vec![]);
            w.editor.chosen = chosen;
            // Enter in the field.
            let id = Id::new(("formula", 0_usize));
            w.ctx.memory_mut(|m| m.request_focus(id));
            w.picture(vec![]);
            w.picture(vec![Event::Key {
                key: egui::Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }]);
            w.picture(vec![]);
            assert_eq!(w.drawn(), drawn);
        }
    }

    #[test]
    fn a_choice_moves_along_and_ends_with_the_table() {
        let mut w = Window::with_frames(4);
        let library = factory_library();
        let access = Access {
            params: &w.params,
            shared: &w.shared,
            library: &library,
        };
        // Left over from a longer choice before an undo.
        w.editor.chosen = Some((1, 1));
        let table = w.editor.table(&w.shared).unwrap();
        w.editor.move_frames(&access, &table, &(1..=1), true);
        assert_eq!(w.editor.chosen, None, "the one that is heard moves on");
        let position = w.params.get(w.editor.id(OscParam::Position));
        assert!((position - 2.0 / 3.0).abs() < 1.0e-3);
        w.editor.move_frames(&access, &table, &(1..=2), true);
        assert_eq!(w.editor.chosen, Some((2, 3)));
        w.editor.start_new(&access);
        assert_eq!(w.editor.chosen, None);
        w.editor.chosen = Some((0, 1));
        w.editor.edit_copy(&access, 2);
        assert_eq!(w.editor.chosen, None);
    }

    #[test]
    fn all_examples_are_formulas() {
        for (name, formula) in FORMULAS {
            assert!(Formula::read(formula).is_ok(), "{name}");
        }
    }

    #[test]
    fn undo_and_redo_go_through_the_steps() {
        let mut w = Window::with_frames(2);
        w.position(0.0);
        w.draw();
        w.position(1.0);
        w.draw();
        assert_eq!(w.drawn(), [true, true]);
        w.step(true);
        assert_eq!(w.drawn(), [true, false]);
        w.step(true);
        w.step(true);
        assert_eq!(w.drawn(), [false, false]);
        w.step(false);
        w.step(false);
        w.step(false);
        assert_eq!(w.drawn(), [true, true]);
    }

    #[test]
    fn a_loaded_project_is_safe_from_edits_of_the_one_before() {
        let mut w = Window::with_frames(1);
        w.draw();
        assert_eq!(w.drawn(), [true]);
        w.load(2);
        w.picture(vec![]);
        w.step(true);
        assert_eq!(w.drawn(), [false, false]);
        // Loaded in the middle of a drag.
        w.mouse(true);
        assert!(w.editor.drag.is_some());
        w.shared.own_tables().set(0, None);
        w.picture(vec![]);
        assert!(w.editor.drag.is_none());
    }

    #[test]
    fn a_copy_of_a_built_in_table_looks_the_same() {
        let library = factory_library();
        for table in library.iter() {
            let copy = copy_of(Some(table)).build();
            assert_eq!(copy.frame_count(), table.frame_count());
            for position in [0.0, 0.3, 1.0] {
                let (mut a, mut b) = ([0.0; 100], [0.0; 100]);
                table.draw_cycle(position, &mut a);
                copy.draw_cycle(position, &mut b);
                let worst = a
                    .iter()
                    .zip(&b)
                    .fold(0.0_f32, |w, (a, b)| w.max((a - b).abs()));
                assert!(worst < 0.02, "{} at {position}: {worst}", table.name());
            }
        }
    }

    #[test]
    fn a_bar_is_as_high_as_the_mouse() {
        for height in [0.1, 0.5, 1.0] {
            assert!((height_of(level_at(height)) - height).abs() < 1.0e-6);
        }
        assert_eq!(level_at(0.01), 0.0);
    }
}
