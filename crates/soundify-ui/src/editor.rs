//! The main screen: header, all sound sources, envelope and keyboard.

use egui::{pos2, vec2, Color32, Frame, Margin, Pos2, RichText, Ui, Vec2};
use std::sync::Arc;

use soundify_dsp::{
    LfoShape, ModSource, Part, Tables, Wavetable, EXTRA_ENVELOPES, LFO_COUNT, LFO_KINDS,
    LFO_SHAPES, LOOP_MODES, MACRO_COUNT, OSCILLATOR_COUNT, OSCILLATOR_KINDS,
};
use soundify_files::Downloads;
use soundify_model::{
    envelope_settings, patch, Choice, OscParam, Oscillator, ParamAccess, ParamId, SharedState,
};

use crate::arp_panel::arp_panel;
use crate::book::Book;
use crate::choice_menu::choice_menu;
use crate::clip_panel::ClipPanel;
use crate::effects_panel::EffectsPanel;
use crate::envelope_view::envelope_view;
use crate::filter_panel::FilterPanel;
use crate::instrument_panel::{first_choice, InstrumentPanel};
use crate::keyboard::Keyboard;
use crate::knob::{knob, KNOB_WIDTH};
use crate::lfo_view::LfoView;
use crate::macro_field;
use crate::matrix_panel::MatrixPanel;
use crate::meter::Meter;
use crate::mixer::{mixer, toggle};
use crate::number::number;
use crate::preset_panel::Presets;
use crate::sample_panel::SamplePanel;
use crate::scope_view::ScopeView;
use crate::sources::{light_up_for, source_chip, Sound};
use crate::table_editor::TableEditor;
use crate::theme;
use crate::wave_view::WaveView;

/// Room in the header for one small button of the program around the screen.
pub const FREE_PLACE: Pos2 = pos2(118.0, 13.0);
/// Size the screen is made for, in points.
pub const EDITOR_SIZE: Vec2 = vec2(1180.0, 698.0);

/// Width of the filter section; the oscillators share the rest.
const FILTER_WIDTH: f32 = 252.0;
/// Height of what the tabs exchange.
const TAB_HEIGHT: f32 = 338.0;
const WAVE_HEIGHT: f32 = 120.0;
const MENU_HEIGHT: f32 = 22.0;
const CURVE_HEIGHT: f32 = 126.0;
const ENVELOPE_VIEW: Vec2 = vec2(96.0, 70.0);
const ENVELOPES_WIDTH: f32 = 396.0;
const LFO_HEIGHT: f32 = 70.0;
const METER_HEIGHT: f32 = 10.0;
/// The line below the keys and the gap above it.
const HINT_HEIGHT: f32 = 26.0;
const KEYBOARD_HEIGHT: f32 = 72.0;
/// Settings as numbers: the pitch, and below it unison.
const NUMBERS: [&[OscParam]; 2] = [
    &[
        OscParam::Octave,
        OscParam::Semitones,
        OscParam::Fine,
        OscParam::Pitch,
        OscParam::Pan,
    ],
    &[
        OscParam::Unison,
        OscParam::Detune,
        OscParam::Blend,
        OscParam::Width,
    ],
];
const KNOBS: [OscParam; 4] = [
    OscParam::Position,
    OscParam::WarpAmount,
    OscParam::Warp2Amount,
    OscParam::Level,
];
const SAMPLE_KNOBS: [OscParam; 4] = [
    OscParam::Start,
    OscParam::End,
    OscParam::LoopStart,
    OscParam::Level,
];
const GRAIN_KNOBS: [OscParam; 4] = [
    OscParam::GrainSize,
    OscParam::GrainRate,
    OscParam::Spray,
    OscParam::Level,
];
const SPECTRAL_KNOBS: [OscParam; 4] = [
    OscParam::Stretch,
    OscParam::Shift,
    OscParam::Smear,
    OscParam::Level,
];
const INSTRUMENT_KNOBS: [OscParam; 2] = [OscParam::Start, OscParam::Level];
const SUB: [ParamId; 3] = [ParamId::SUB_SHAPE, ParamId::SUB_OCTAVE, ParamId::SUB_LEVEL];
const NOISE: [ParamId; 2] = [ParamId::NOISE_KIND, ParamId::NOISE_LEVEL];

/// What the large area in the middle shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Tab {
    #[default]
    Oscillators,
    Mixer,
    Effects,
    Arpeggiator,
    Sequencer,
    Matrix,
    Presets,
}

/// For the instruments of the list.
struct Downloader(Box<dyn Downloads>);

impl std::fmt::Debug for Downloader {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Downloader")
    }
}

/// What the screen remembers that is not part of the sound.
#[derive(Debug)]
pub struct Editor {
    tables: Tables,
    waves: [WaveView; OSCILLATOR_COUNT],
    table_editors: [TableEditor; OSCILLATOR_COUNT],
    samples: [SamplePanel; OSCILLATOR_COUNT],
    instruments: [InstrumentPanel; OSCILLATOR_COUNT],
    /// Only the app can download.
    downloads: Option<Downloader>,
    filters: FilterPanel,
    keyboard: Keyboard,
    meter: Meter,
    hint: &'static str,
    /// The envelope and the LFO that are shown.
    envelope: usize,
    lfo: usize,
    lfo_view: LfoView,
    matrix: MatrixPanel,
    tab: Tab,
    effects: EffectsPanel,
    clips: ClipPanel,
    scope: ScopeView,
    presets: Presets,
    book: Book,
}

impl Editor {
    /// `computer_keys`: whether letters on the computer keyboard play notes. Only for
    /// windows that are told when they lose the focus; otherwise notes would hang.
    /// `library` are the built-in wavetables.
    pub fn new(computer_keys: bool, library: Arc<[Wavetable]>) -> Self {
        Self {
            tables: Tables::new(library),
            table_editors: Oscillator::ALL.map(TableEditor::new),
            samples: Oscillator::ALL.map(SamplePanel::new),
            instruments: Oscillator::ALL.map(InstrumentPanel::new),
            downloads: None,
            filters: FilterPanel::default(),
            waves: Default::default(),
            keyboard: Keyboard::new(computer_keys),
            meter: Meter::default(),
            envelope: 0,
            lfo: 0,
            lfo_view: LfoView::default(),
            matrix: MatrixPanel::default(),
            tab: Tab::default(),
            effects: EffectsPanel::default(),
            clips: ClipPanel::default(),
            scope: ScopeView::default(),
            presets: Presets::new(computer_keys),
            book: Book::default(),
            hint: if computer_keys {
                "Play: A S D F … (white keys), W E T … (black keys), left and right arrow (octave), or the mouse"
            } else {
                "Play with MIDI notes from your DAW, or click the keys"
            },
        }
    }

    /// Lets the user download instruments.
    pub fn with_downloads(mut self, downloads: Box<dyn Downloads>) -> Self {
        self.downloads = Some(Downloader(downloads));
        self
    }

    /// Shows all waves as a line, or as a landscape.
    pub fn set_flat_waves(&mut self, flat: bool) {
        self.waves.iter_mut().for_each(|w| w.set_flat(flat));
    }

    /// Draws the whole screen and applies all input.
    pub fn show(&mut self, ui: &mut Ui, params: &dyn ParamAccess, shared: &SharedState) {
        ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
        self.presets.watch(ui, params, shared);
        let assignments = shared.matrix().assignments();
        let sound = &Sound {
            params,
            shared,
            assignments: &assignments,
        };
        self.header(ui, sound);
        // The DAW can change them too, when it loads a project.
        if self.tables.set_own(&shared.own_tables().playable()) {
            self.waves.iter_mut().for_each(WaveView::refresh);
        }
        let downloads = self.downloads.as_ref().map(|d| &*d.0);
        for instrument in &mut self.instruments {
            instrument.take_file(ui, shared, downloads);
        }
        for sample in &mut self.samples {
            sample.take_file(ui, params, shared);
        }
        self.effects.take_file(ui, shared);
        for editor in &mut self.table_editors {
            editor.show(ui.ctx(), params, shared, self.tables.library());
        }
        self.book.show(ui.ctx(), sound, &mut self.presets);
        match self.tab {
            Tab::Oscillators => self.oscillators(ui, sound),
            Tab::Mixer => mixer(ui, sound, TAB_HEIGHT),
            Tab::Effects => self.effects.show(ui, sound, TAB_HEIGHT),
            Tab::Arpeggiator => arp_panel(ui, sound, TAB_HEIGHT),
            Tab::Sequencer => self.clips.show(ui, sound, TAB_HEIGHT),
            Tab::Matrix => self.matrix.show(ui, sound, TAB_HEIGHT),
            Tab::Presets => self.presets.show(ui, sound, TAB_HEIGHT),
        }
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                let row = ui.horizontal_top(|ui| {
                    let accent = theme::ACCENT_SUB;
                    small_source(ui, sound, "SUB", accent, ParamId::SUB_ENABLED, &SUB);
                    let accent = theme::ACCENT_NOISE;
                    small_source(ui, sound, "NOISE", accent, ParamId::NOISE_ENABLED, &NOISE);
                });
                voice_row(ui, sound, row.response.rect.width());
            });
            let top_down = egui::Layout::top_down(egui::Align::Min);
            ui.allocate_ui_with_layout(vec2(ENVELOPES_WIDTH, 0.0), top_down, |ui| {
                self.envelopes(ui, sound);
            });
            let rest = vec2(ui.available_width(), 0.0);
            ui.allocate_ui_with_layout(rest, top_down, |ui| self.lfos(ui, sound));
        });
        // Room that is left in a high window goes to the keys.
        let spare = ui.available_height() - HINT_HEIGHT;
        let height = spare.clamp(KEYBOARD_HEIGHT, 3.0 * KEYBOARD_HEIGHT);
        let size = vec2(ui.available_width(), height);
        let (held, pressed) = self.keyboard.show(ui, size, shared.sounding_keys());
        shared.set_keys(held, pressed);
        shared.midi_knobs().end_picture();
        ui.label(
            RichText::new(self.hint)
                .font(theme::small_font())
                .color(theme::TEXT_DIM),
        );
    }

    /// Chooses what the large area in the middle shows.
    fn tabs(&mut self, ui: &mut Ui, sound: &Sound) {
        ui.spacing_mut().item_spacing.x = 4.0;
        for (tab, name, hint) in [
            (Tab::Oscillators, "OSC", "Oscillators and filters"),
            (Tab::Mixer, "MIX", "Loudness and way of all sources"),
            (Tab::Effects, "FX", "Effects"),
            (
                Tab::Arpeggiator,
                "ARP",
                "Plays held keys one after the other",
            ),
            (
                Tab::Sequencer,
                "SEQ",
                "Plays patterns of notes that you draw",
            ),
            (
                Tab::Matrix,
                "MATRIX",
                "Everything that moves knobs, in a list",
            ),
        ] {
            let text = RichText::new(name).font(theme::title_font());
            let button = egui::Button::new(text)
                .selected(self.tab == tab)
                .min_size(vec2(40.0, 28.0));
            let button = ui.add(button);
            // Some of what a source moves may be on another page.
            light_up_for(ui, button.rect, sound, |id| {
                page_to_open(id, self.tab) == Some(tab)
            });
            if button.on_hover_text(hint).clicked() {
                self.tab = tab;
            }
        }
    }

    fn oscillators(&mut self, ui: &mut Ui, sound: &Sound) {
        ui.horizontal_top(|ui| {
            let gap = ui.spacing().item_spacing.x;
            let width = (ui.available_width() - FILTER_WIDTH) / OSCILLATOR_COUNT as f32 - gap;
            let top_down = egui::Layout::top_down(egui::Align::Min);
            let recordings = self.samples.iter_mut().zip(&mut self.instruments);
            let editors = self.table_editors.iter_mut().zip(recordings);
            let downloads = self.downloads.as_ref().map(|d| &*d.0);
            for (wave, (editor, (sample, instrument))) in self.waves.iter_mut().zip(editors) {
                ui.allocate_ui_with_layout(vec2(width, 0.0), top_down, |ui| {
                    let panels = (editor, sample, instrument);
                    oscillator(ui, wave, panels, sound, &self.tables, downloads);
                });
            }
            ui.allocate_ui_with_layout(vec2(FILTER_WIDTH, 0.0), top_down, |ui| {
                section(ui, |ui| self.filters.show(ui, sound, CURVE_HEIGHT));
            });
        });
    }

    /// Two rows: pages and presets above, what moves and what is heard below.
    fn header(&mut self, ui: &mut Ui, sound: &Sound) {
        const ROW: f32 = 30.0;
        const GAP: f32 = 4.0;
        let shared = sound.shared;
        let from_right = egui::Layout::right_to_left(egui::Align::Center);
        ui.allocate_ui(vec2(ui.available_width(), ROW), |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("SOUNDIFY").size(22.0).strong());
                // Beside the place for the program around the screen.
                ui.add_space(30.0);
                self.tabs(ui, sound);
                ui.add_space(8.0);
                ui.with_layout(from_right, |ui| {
                    ui.spacing_mut().item_spacing.x = GAP;
                    self.book.button(ui);
                    self_test(ui, shared);
                    ui.add_space(6.0);
                    let open = self.tab == Tab::Presets;
                    let size = vec2(ui.available_width(), 28.0);
                    let layout = egui::Layout::left_to_right(egui::Align::Center);
                    ui.allocate_ui_with_layout(size, layout, |ui| {
                        if self.presets.bar(ui, sound, open) {
                            self.tab = if open {
                                Tab::Oscillators
                            } else {
                                self.presets.open();
                                Tab::Presets
                            };
                        }
                    });
                });
            });
        });
        ui.allocate_ui(vec2(ui.available_width(), macro_field::SIZE.y), |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = GAP;
                for i in 0..MACRO_COUNT {
                    macro_field::macro_field(ui, sound, i);
                }
                ui.add_space(4.0);
                for (source, name) in [
                    (ModSource::Velocity, "VELO"),
                    (ModSource::Note, "NOTE"),
                    (ModSource::Wheel, "WHEEL"),
                ] {
                    source_chip(ui, sound, source, name, false);
                }
                ui.with_layout(from_right, |ui| {
                    ui.spacing_mut().item_spacing.x = GAP;
                    let top_down = egui::Layout::top_down(egui::Align::Min);
                    const FIELDS: f32 = 104.0;
                    ui.allocate_ui_with_layout(vec2(FIELDS, macro_field::SIZE.y), top_down, |ui| {
                        ui.spacing_mut().item_spacing.y = 3.0;
                        number(ui, sound, ParamId::MASTER, FIELDS, theme::ACCENT_MAIN);
                        self.meter
                            .show(ui, vec2(FIELDS, METER_HEIGHT), shared.take_peak());
                    });
                    ui.allocate_ui_with_layout(vec2(70.0, macro_field::SIZE.y), top_down, |ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        number(ui, sound, ParamId::BEND_RANGE, 70.0, theme::ACCENT_MAIN);
                        ui.label(
                            RichText::new(format!("Voices: {}", shared.voices()))
                                .font(theme::small_font())
                                .color(theme::TEXT_DIM),
                        );
                    });
                    let size = vec2(ui.available_width().max(20.0), macro_field::SIZE.y);
                    self.scope.show(ui, size, shared);
                });
            });
        });
    }

    /// One of the envelopes. Their names are the sources to drag onto knobs.
    fn envelopes(&mut self, ui: &mut Ui, sound: &Sound) {
        section(ui, |ui| {
            ui.horizontal(|ui| {
                let sources = (0..=EXTRA_ENVELOPES).map(ModSource::Envelope);
                choose(ui, sound, "ENV", sources, &mut self.envelope);
                if self.envelope == 0 {
                    ui.label(
                        RichText::new("Volume")
                            .font(theme::small_font())
                            .color(theme::TEXT_DIM),
                    );
                }
            });
            ui.horizontal(|ui| {
                let value = |id: ParamId| id.spec().curve.value(sound.params.get(id));
                let settings = envelope_settings(self.envelope, value);
                envelope_view(ui, ENVELOPE_VIEW, &settings, theme::ACCENT_ENV);
                for id in ParamId::envelope(self.envelope) {
                    knob(ui, sound, id, theme::ACCENT_ENV);
                }
            });
            let extras = ParamId::envelope_extras(self.envelope);
            numbers(ui, sound, &extras, theme::ACCENT_ENV);
        });
    }

    /// One of the LFOs.
    fn lfos(&mut self, ui: &mut Ui, sound: &Sound) {
        let (params, shared) = (sound.params, sound.shared);
        let ids = ParamId::lfo(self.lfo);
        let kind = ids.kind.spec().curve.value(params.get(ids.kind)) as usize;
        section(ui, |ui| {
            ui.horizontal(|ui| {
                ui.scope(|ui| {
                    ui.spacing_mut().item_spacing.x = 3.0;
                    let sources = (0..LFO_COUNT).map(ModSource::Lfo);
                    choose(ui, sound, "LFO", sources, &mut self.lfo);
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 3.0;
                    let on = params.get(ids.sync) >= 0.5;
                    let text = RichText::new("SYNC").font(theme::small_font());
                    let button = ui.selectable_label(on, text);
                    let hint = "Follow the tempo, or run freely in Hz";
                    if button.on_hover_text(hint).clicked() {
                        params.change(ids.sync, if on { 0.0 } else { 1.0 });
                    }
                    lfo_menu(ui, sound, self.lfo, kind);
                });
            });
            ui.horizontal(|ui| {
                let synced = params.get(ids.sync) >= 0.5;
                let rate = if synced { ids.sync_rate } else { ids.rate };
                let gap = ui.spacing().item_spacing.x;
                // The first picture of a window can be narrower than it.
                let width = ui.available_width() - 2.0 * (KNOB_WIDTH + gap);
                let size = vec2(width.max(20.0), LFO_HEIGHT);
                let (view, accent) = (&mut self.lfo_view, theme::ACCENT_LFO);
                if (1..LFO_KINDS.len()).contains(&kind) {
                    view.show_way(ui, size, self.lfo, shared.lfo_value(self.lfo), accent);
                } else {
                    let matrix = shared.matrix();
                    let (shape, phase) = (matrix.shape(self.lfo), shared.lfo_phase(self.lfo));
                    if let Some(new) = view.show(ui, size, &shape, phase, accent) {
                        matrix.set_shape(self.lfo, new);
                    }
                }
                knob(ui, sound, rate, accent);
                knob(ui, sound, ids.mode, accent);
            });
            let extras = [ids.delay, ids.rise, ids.smooth];
            numbers(ui, sound, &extras, theme::ACCENT_LFO);
        });
    }
}

/// The menu for what an LFO gives: a ready-made shape to start from, or chance.
fn lfo_menu(ui: &mut Ui, sound: &Sound, lfo: usize, kind: usize) {
    let id = ParamId::lfo(lfo).kind;
    let change = |kind: usize| {
        let position = id.spec().curve.position(kind as f32);
        sound.params.change(id, position);
    };
    let name = ["Shape", "Random", "Smooth", "Chaos"].get(kind);
    let text = RichText::new(*name.unwrap_or(&"Shape")).font(theme::small_font());
    let menu = ui.menu_button(text, |ui| {
        for (i, name) in LFO_SHAPES.iter().enumerate() {
            if ui.button(*name).clicked() {
                sound
                    .shared
                    .matrix()
                    .set_shape(lfo, LfoShape::ready_made(i));
                change(0);
                ui.close_menu();
            }
        }
        if ui.button("Drawn shape").clicked() {
            change(0);
            ui.close_menu();
        }
        ui.separator();
        for (i, name) in LFO_KINDS.iter().enumerate().skip(1) {
            if ui.selectable_label(i == kind, *name).clicked() {
                change(i);
                ui.close_menu();
            }
        }
    });
    menu.response
        .on_hover_text("Ready-made shapes, random values or chaos");
}

/// A row of settings as numbers.
fn numbers(ui: &mut Ui, sound: &Sound, ids: &[ParamId], accent: Color32) {
    ui.horizontal(|ui| {
        let gap = 4.0;
        ui.spacing_mut().item_spacing.x = gap;
        let width = (ui.available_width() + gap) / ids.len() as f32 - gap;
        for id in ids {
            number(ui, sound, *id, width.max(20.0), accent);
        }
    });
}

/// The button that plays the self-test phrase.
fn self_test(ui: &mut Ui, shared: &SharedState) {
    let running = shared.self_test_is_running();
    let text = if running { "⏹ Stop" } else { "▶ Self-test" };
    let button =
        egui::Button::new(RichText::new(text).font(theme::title_font())).min_size(vec2(96.0, 28.0));
    let hint =
        "Plays a short phrase with the current sound: bass, arpeggio, very high notes, chord";
    if ui.add(button).on_hover_text(hint).clicked() {
        shared.click_self_test();
    }
}

/// The page with a knob that sources can move, if `open` does not show it.
fn page_to_open(id: ParamId, open: Tab) -> Option<Tab> {
    let page = match id.part()? {
        Part::Oscillator(_) | Part::Filter(_) => Tab::Oscillators,
        Part::Effects => Tab::Effects,
        // On every page.
        Part::Sub | Part::Noise | Part::Amp | Part::Master => return None,
    };
    let here = page == open || open == Tab::Mixer && crate::mixer::shows(id);
    (!here).then_some(page)
}

/// Names of sources of the same kind: a click shows one, dragging assigns it.
fn choose(
    ui: &mut Ui,
    sound: &Sound,
    kind: &str,
    sources: impl Iterator<Item = ModSource>,
    chosen: &mut usize,
) {
    for (i, source) in sources.enumerate() {
        let name = match i {
            0 => format!("{kind} 1"),
            i => (i + 1).to_string(),
        };
        let chip = source_chip(ui, sound, source, &name, i == *chosen);
        // Only the knobs of the first envelope can be moved.
        if source == ModSource::Envelope(0) && *chosen != 0 {
            light_up_for(ui, chip.rect, sound, |id| id.part() == Some(Part::Amp));
        }
        if chip.clicked() {
            *chosen = i;
        }
    }
}

fn panel() -> Frame {
    Frame::new()
        .fill(theme::PANEL)
        .corner_radius(6.0)
        .inner_margin(Margin::same(10))
}

/// A panel over the whole available width.
pub(crate) fn section(ui: &mut Ui, content: impl FnOnce(&mut Ui)) {
    panel().show(ui, |ui| {
        ui.set_width(ui.available_width());
        content(ui);
    });
}

/// A panel in the colour of its sound source, so that sources are easy to tell apart. Grey and
/// flat while the source is off.
fn source_panel(ui: &mut Ui, accent: Color32, on: bool, content: impl FnOnce(&mut Ui)) {
    let (fill, edge) = if on {
        let fill = theme::tinted(theme::PANEL, accent, 0.07);
        (fill, theme::tinted(theme::PANEL, accent, 0.45))
    } else {
        let fill = theme::tinted(theme::PANEL, theme::BACKGROUND, 0.5);
        (fill, theme::tinted(theme::PANEL, theme::LINE, 0.6))
    };
    let frame = panel()
        .fill(fill)
        .stroke(egui::Stroke::new(1.0_f32, edge))
        // One less than other panels, for the line around it.
        .inner_margin(Margin::same(9));
    let rect = frame.show(ui, content).response.rect;
    if on {
        let top = egui::Rect::from_min_size(rect.min, vec2(rect.width(), 3.0));
        // Cut from the whole panel, so that it has the same round corners.
        let painter = ui.painter().with_clip_rect(top.intersect(ui.clip_rect()));
        painter.rect_filled(rect, 6.0, accent);
    }
}

pub(crate) fn title(ui: &mut Ui, text: &str, color: Color32) {
    ui.label(
        RichText::new(text)
            .font(theme::title_font())
            .strong()
            .color(color),
    );
}

fn oscillator(
    ui: &mut Ui,
    wave: &mut WaveView,
    (editor, sample, instrument): (&mut TableEditor, &mut SamplePanel, &mut InstrumentPanel),
    sound: &Sound,
    tables: &Tables,
    downloads: Option<&dyn Downloads>,
) {
    let (params, shared) = (sound.params, sound.shared);
    let which = editor.oscillator();
    let id = |p| ParamId::osc(which, p);
    let (name, accent) = match which {
        Oscillator::A => ("OSC A", theme::ACCENT_A),
        Oscillator::B => ("OSC B", theme::ACCENT_B),
        Oscillator::C => ("OSC C", theme::ACCENT_C),
    };
    let on = params.get(id(OscParam::Enabled)) >= 0.5;
    let accent = if on { accent } else { theme::TEXT_DIM };
    let oscillators = patch(|id| params.get(id)).oscillators;
    let kind = oscillators[which as usize].kind;
    source_panel(ui, accent, on, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            switch(ui, params, id(OscParam::Enabled));
            kind_menu(ui, sound, which, kind, name, accent);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 3.0;
                ui.spacing_mut().button_padding.x = 3.0;
                if kind == 0 {
                    editor.choose_table(ui, params, shared, tables.library());
                } else if kind == 4 {
                    instrument.choose(ui, shared, downloads);
                } else {
                    sample.choose(ui, shared);
                }
            });
        });
        let size = vec2(ui.available_width(), WAVE_HEIGHT);
        if kind == 0 {
            wave.show(ui, size, sound, tables, &oscillators, which, accent);
        } else if kind == 4 {
            instrument.picture(ui, size, shared, downloads, accent);
        } else {
            sample.picture(ui, size, params, shared, kind == 2, accent);
        }
        for row in NUMBERS {
            let row: Vec<ParamId> = row.iter().map(|p| id(*p)).collect();
            numbers(ui, sound, &row, accent);
        }
        ui.horizontal(|ui| {
            ui.set_height(MENU_HEIGHT);
            let gap = ui.spacing().item_spacing.x;
            let width = ((ui.available_width() - gap) / 2.0).max(20.0);
            if kind == 4 {
                // The instrument knows its keys and loops.
                return;
            }
            if kind != 0 {
                let count = [1.0, 2.0, 3.0, 4.0][kind.min(3)];
                let width = (2.0 * width + gap * (2.0 - count)) / count;
                number(ui, sound, id(OscParam::Root), width, accent);
                if kind == 3 {
                    number(ui, sound, id(OscParam::Scan), width, accent);
                    number(ui, sound, id(OscParam::Clean), width, accent);
                }
                if kind != 2 {
                    list_menu(ui, params, id(OscParam::LoopMode), &LOOP_MODES, width);
                } else {
                    number(ui, sound, id(OscParam::Scan), width, accent);
                    number(ui, sound, id(OscParam::Scatter), width, accent);
                }
                return;
            }
            for (i, hint) in ["Warp 1", "Warp 2, of what warp 1 makes"]
                .iter()
                .enumerate()
            {
                choice_menu(ui, params, &Choice::warp(which, i), width, hint);
            }
        });
        let knobs: &[OscParam] = match kind {
            0 => &KNOBS,
            1 => &SAMPLE_KNOBS,
            2 => &GRAIN_KNOBS,
            3 => &SPECTRAL_KNOBS,
            _ => &INSTRUMENT_KNOBS,
        };
        ui.horizontal(|ui| {
            for param in knobs {
                knob(ui, sound, id(*param), accent);
            }
        });
    });
}

/// The name of an oscillator; a click chooses what it plays.
fn kind_menu(
    ui: &mut Ui,
    sound: &Sound,
    which: Oscillator,
    chosen: usize,
    name: &str,
    accent: Color32,
) {
    let params = sound.params;
    let [id, scan] = [OscParam::Kind, OscParam::Scan].map(|p| ParamId::osc(which, p));
    let text = RichText::new(format!("{name} ⏷")).font(theme::title_font());
    ui.menu_button(text.color(accent), |ui| {
        for (i, kind) in OSCILLATOR_KINDS.iter().enumerate() {
            if ui.selectable_label(i == chosen, *kind).clicked() {
                params.change(id, id.spec().curve.position(i as f32));
                // Standing still is a surprise for who has not heard the recording yet.
                if i == 3 && chosen != 3 && params.get(scan) == scan.spec().default {
                    params.change(scan, scan.spec().curve.position(1.0));
                }
                let instruments = sound.shared.instruments();
                if i == 4 && instruments.save(which as usize).is_none() {
                    instruments.set(which as usize, Some(first_choice()));
                }
                ui.close_menu();
            }
        }
    })
    .response
    .on_hover_text("Wavetable, a recording, its grains or tones, or an instrument");
}

/// A menu for a choice that one parameter holds.
fn list_menu(ui: &mut Ui, params: &dyn ParamAccess, id: ParamId, names: &[&str], width: f32) {
    let spec = id.spec();
    egui::ComboBox::from_id_salt(id)
        .selected_text(spec.text(params.get(id)))
        .width(width)
        .show_ui(ui, |ui| {
            for (i, name) in names.iter().enumerate() {
                let position = spec.curve.position(i as f32);
                let chosen = params.get(id) == position;
                if ui.selectable_label(chosen, *name).clicked() {
                    params.change(id, position);
                }
            }
        });
}

/// Checkbox that switches a section on or off.
pub(crate) fn switch(ui: &mut Ui, params: &dyn ParamAccess, id: ParamId) {
    let mut on = params.get(id) >= 0.5;
    let response = ui.checkbox(&mut on, "");
    if response.on_hover_text("Switch on or off").changed() {
        params.change(id, if on { 1.0 } else { 0.0 });
    }
}

/// How notes follow each other: one at a time, gliding.
fn voice_row(ui: &mut Ui, sound: &Sound, width: f32) {
    let (params, accent) = (sound.params, theme::ACCENT_MAIN);
    ui.allocate_ui_with_layout(
        vec2(width, 24.0),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            let button = |ui: &mut Ui, id: ParamId, hint: &str| {
                toggle(ui, params, id, id.spec().label, hint, accent);
            };
            button(ui, ParamId::MONO, "Only one note at a time: the newest key");
            let hint = "With MONO: play the next key before you let go, and the note slides on without starting again";
            button(ui, ParamId::LEGATO, hint);
            let rest = ui.available_width() - 62.0 - ui.spacing().item_spacing.x;
            number(ui, sound, ParamId::GLIDE, rest.max(20.0), accent);
            let hint = "Glide from the last note even if its key is up. Otherwise only while a key is held";
            button(ui, ParamId::GLIDE_ALWAYS, hint);
        },
    );
}

/// A sound source that needs only a switch and a few knobs.
fn small_source(
    ui: &mut Ui,
    sound: &Sound,
    name: &str,
    accent: Color32,
    enabled: ParamId,
    knobs: &[ParamId],
) {
    let params = sound.params;
    let on = params.get(enabled) >= 0.5;
    let accent = if on { accent } else { theme::TEXT_DIM };
    source_panel(ui, accent, on, |ui| {
        ui.vertical(|ui| {
            ui.horizontal(|ui| {
                switch(ui, params, enabled);
                title(ui, name, accent);
            });
            ui.horizontal(|ui| {
                for id in knobs {
                    knob(ui, sound, *id, accent);
                }
            });
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Context, RawInput, Rect};
    use soundify_dsp::factory_library;
    use soundify_model::ParamStore;

    #[test]
    fn a_page_lights_up_only_for_what_the_open_one_lacks() {
        let position = ParamId::osc(Oscillator::A, OscParam::Position);
        let level = ParamId::osc(Oscillator::A, OscParam::Level);
        let size = ParamId::effect(1, 7).find(|id| id.part().is_some());
        let size = size.expect("a knob of an effect");
        for (id, open, page) in [
            (position, Tab::Oscillators, None),
            (position, Tab::Mixer, Some(Tab::Oscillators)),
            (level, Tab::Mixer, None),
            (ParamId::FILTER_CUTOFF, Tab::Mixer, None),
            (level, Tab::Effects, Some(Tab::Oscillators)),
            (size, Tab::Oscillators, Some(Tab::Effects)),
            (size, Tab::Effects, None),
            (ParamId::SUB_LEVEL, Tab::Matrix, None),
            (ParamId::MASTER, Tab::Matrix, None),
        ] {
            assert_eq!(page_to_open(id, open), page, "{}", id.spec().key);
        }
        assert_eq!(size.chain_and_effect(), Some((1, Some(7))));
        assert_eq!(position.chain_and_effect(), None);
    }

    #[test]
    fn the_screen_can_be_drawn_in_any_size() {
        let (params, shared) = (ParamStore::default(), SharedState::default());
        for source in ModSource::all() {
            shared.matrix().assign(source, ParamId::FILTER_CUTOFF);
        }
        let mut editor = Editor::new(true, factory_library());
        let tabs = [
            Tab::Oscillators,
            Tab::Mixer,
            Tab::Effects,
            Tab::Arpeggiator,
            Tab::Matrix,
        ];
        for size in [vec2(1.0, 1.0), vec2(300.0, 200.0), EDITOR_SIZE] {
            let ctx = Context::default();
            for (lfo, tab) in tabs.into_iter().enumerate() {
                editor.tab = tab;
                editor.lfo = lfo % LFO_COUNT;
                editor.envelope = lfo % 3;
                let input = RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                    ..RawInput::default()
                };
                let _ = ctx.run(input, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| editor.show(ui, &params, &shared));
                });
            }
        }
    }
}
