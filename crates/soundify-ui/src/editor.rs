//! The main screen: header, all sound sources, envelope and keyboard.

use egui::{vec2, Color32, Frame, Margin, RichText, Ui, Vec2};
use std::sync::Arc;

use soundify_dsp::{
    EnvelopeSettings, LfoShape, ModSource, Tables, Wavetable, EXTRA_ENVELOPES, LFO_COUNT,
    LFO_SHAPES, LOOP_MODES, MACRO_COUNT, OSCILLATOR_COUNT, OSCILLATOR_KINDS,
};
use soundify_model::{patch, Choice, OscParam, Oscillator, ParamAccess, ParamId, SharedState};

use crate::arp_panel::arp_panel;
use crate::choice_menu::choice_menu;
use crate::effects_panel::EffectsPanel;
use crate::envelope_view::envelope_view;
use crate::filter_panel::FilterPanel;
use crate::keyboard::Keyboard;
use crate::knob::{knob, KNOB_WIDTH};
use crate::lfo_view::LfoView;
use crate::matrix_panel::MatrixPanel;
use crate::meter::Meter;
use crate::mixer::mixer;
use crate::number::number;
use crate::sample_panel::SamplePanel;
use crate::sources::{chip_at, label_rect, source_chip, Sound};
use crate::table_editor::TableEditor;
use crate::theme;
use crate::wave_view::WaveView;

/// Size the screen is made for, in points.
pub const EDITOR_SIZE: Vec2 = vec2(1180.0, 668.0);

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
const METER: Vec2 = vec2(110.0, 10.0);
const KEYBOARD_HEIGHT: f32 = 72.0;
/// Settings as numbers: the pitch, and below it unison.
const NUMBERS: [[OscParam; 4]; 2] = [
    [
        OscParam::Octave,
        OscParam::Semitones,
        OscParam::Fine,
        OscParam::Pan,
    ],
    [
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
    Matrix,
}

/// What the screen remembers that is not part of the sound.
#[derive(Debug)]
pub struct Editor {
    tables: Tables,
    waves: [WaveView; OSCILLATOR_COUNT],
    table_editors: [TableEditor; OSCILLATOR_COUNT],
    samples: [SamplePanel; OSCILLATOR_COUNT],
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
            hint: if computer_keys {
                "Play: A S D F … (white keys), W E T … (black keys), left and right arrow (octave), or the mouse"
            } else {
                "Play with MIDI notes from your DAW, or click the keys"
            },
        }
    }

    /// Draws the whole screen and applies all input. `extra` adds items to the header.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        params: &dyn ParamAccess,
        shared: &SharedState,
        extra: impl FnOnce(&mut Ui),
    ) {
        ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
        let assignments = shared.matrix().assignments();
        let sound = &Sound {
            params,
            shared,
            assignments: &assignments,
        };
        self.header(ui, sound, extra);
        // The DAW can change them too, when it loads a project.
        if self.tables.set_own(&shared.own_tables().playable()) {
            self.waves.iter_mut().for_each(WaveView::refresh);
        }
        for sample in &mut self.samples {
            sample.take_file(ui, params, shared);
        }
        for editor in &mut self.table_editors {
            editor.show(ui.ctx(), params, shared, self.tables.library());
        }
        match self.tab {
            Tab::Oscillators => self.oscillators(ui, sound),
            Tab::Mixer => mixer(ui, sound, TAB_HEIGHT),
            Tab::Effects => self.effects.show(ui, sound, TAB_HEIGHT),
            Tab::Arpeggiator => arp_panel(ui, sound, TAB_HEIGHT),
            Tab::Matrix => self.matrix.show(ui, sound, TAB_HEIGHT),
        }
        ui.horizontal_top(|ui| {
            small_source(
                ui,
                sound,
                "SUB",
                theme::ACCENT_SUB,
                ParamId::SUB_ENABLED,
                &SUB,
            );
            let accent = theme::ACCENT_NOISE;
            small_source(ui, sound, "NOISE", accent, ParamId::NOISE_ENABLED, &NOISE);
            let top_down = egui::Layout::top_down(egui::Align::Min);
            ui.allocate_ui_with_layout(vec2(ENVELOPES_WIDTH, 0.0), top_down, |ui| {
                self.envelopes(ui, sound);
            });
            let rest = vec2(ui.available_width(), 0.0);
            ui.allocate_ui_with_layout(rest, top_down, |ui| self.lfos(ui, sound));
        });
        let size = vec2(ui.available_width(), KEYBOARD_HEIGHT);
        let (held, pressed) = self.keyboard.show(ui, size);
        shared.set_keys(held, pressed);
        ui.label(
            RichText::new(self.hint)
                .font(theme::small_font())
                .color(theme::TEXT_DIM),
        );
    }

    /// Chooses what the large area in the middle shows.
    fn tabs(&mut self, ui: &mut Ui) {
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
                Tab::Matrix,
                "MATRIX",
                "Everything that moves knobs, in a list",
            ),
        ] {
            let text = RichText::new(name).font(theme::title_font());
            let button = egui::Button::new(text)
                .selected(self.tab == tab)
                .min_size(vec2(40.0, 28.0));
            if ui.add(button).on_hover_text(hint).clicked() {
                self.tab = tab;
            }
        }
    }

    fn oscillators(&mut self, ui: &mut Ui, sound: &Sound) {
        ui.horizontal_top(|ui| {
            let gap = ui.spacing().item_spacing.x;
            let width = (ui.available_width() - FILTER_WIDTH) / OSCILLATOR_COUNT as f32 - gap;
            let top_down = egui::Layout::top_down(egui::Align::Min);
            let editors = self.table_editors.iter_mut().zip(&mut self.samples);
            for (wave, (editor, sample)) in self.waves.iter_mut().zip(editors) {
                ui.allocate_ui_with_layout(vec2(width, 0.0), top_down, |ui| {
                    oscillator(ui, wave, editor, sample, sound, &self.tables);
                });
            }
            ui.allocate_ui_with_layout(vec2(FILTER_WIDTH, 0.0), top_down, |ui| {
                section(ui, |ui| self.filters.show(ui, sound, CURVE_HEIGHT));
            });
        });
    }

    fn header(&mut self, ui: &mut Ui, sound: &Sound, extra: impl FnOnce(&mut Ui)) {
        let shared = sound.shared;
        ui.horizontal(|ui| {
            let layout = egui::Layout::top_down(egui::Align::Min);
            ui.allocate_ui_with_layout(vec2(238.0, 74.0), layout, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("SOUNDIFY").size(22.0).strong());
                    self_test(ui, shared);
                });
                ui.horizontal(|ui| self.tabs(ui));
            });
            ui.add_space(12.0);
            extra(ui);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                knob(ui, sound, ParamId::MASTER, theme::ACCENT_MAIN);
                knob(ui, sound, ParamId::BEND_RANGE, theme::ACCENT_MAIN);
                let layout = egui::Layout::top_down(egui::Align::Min);
                ui.allocate_ui_with_layout(vec2(METER.x, 74.0), layout, |ui| {
                    ui.add_space(20.0);
                    self.meter.show(ui, METER, shared.take_peak());
                    ui.label(
                        RichText::new(format!("Voices: {}", shared.voices()))
                            .font(theme::small_font())
                            .color(theme::TEXT_DIM),
                    );
                });
                for i in (0..MACRO_COUNT).rev() {
                    let id = ParamId::macro_knob(i);
                    let rect = knob(ui, sound, id, theme::ACCENT_MACRO).rect;
                    let (rect, source) = (label_rect(rect), ModSource::Macro(i));
                    chip_at(ui, rect, source, id.spec().label, false);
                }
                ui.allocate_ui_with_layout(vec2(46.0, 74.0), layout, |ui| {
                    ui.spacing_mut().item_spacing.y = 4.0;
                    for (source, name) in [
                        (ModSource::Velocity, "VELO"),
                        (ModSource::Note, "NOTE"),
                        (ModSource::Wheel, "WHEEL"),
                    ] {
                        source_chip(ui, source, name, false);
                    }
                });
            });
        });
    }

    /// One of the envelopes. Their names are the sources to drag onto knobs.
    fn envelopes(&mut self, ui: &mut Ui, sound: &Sound) {
        section(ui, |ui| {
            ui.horizontal(|ui| {
                let sources = (0..=EXTRA_ENVELOPES).map(ModSource::Envelope);
                choose(ui, "ENV", sources, &mut self.envelope);
                if self.envelope == 0 {
                    ui.label(
                        RichText::new("Volume")
                            .font(theme::small_font())
                            .color(theme::TEXT_DIM),
                    );
                }
            });
            ui.horizontal(|ui| {
                let knobs = ParamId::envelope(self.envelope);
                let [attack, decay, sustain, release] =
                    knobs.map(|id| id.spec().curve.value(sound.params.get(id)));
                let settings = EnvelopeSettings {
                    attack,
                    decay,
                    sustain,
                    release,
                };
                envelope_view(ui, ENVELOPE_VIEW, &settings, theme::ACCENT_ENV);
                for id in knobs {
                    knob(ui, sound, id, theme::ACCENT_ENV);
                }
            });
        });
    }

    /// One of the LFOs.
    fn lfos(&mut self, ui: &mut Ui, sound: &Sound) {
        let (params, matrix) = (sound.params, sound.shared.matrix());
        section(ui, |ui| {
            ui.horizontal(|ui| {
                let sources = (0..LFO_COUNT).map(ModSource::Lfo);
                choose(ui, "LFO", sources, &mut self.lfo);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let sync = ParamId::lfo(self.lfo).sync;
                    let on = params.get(sync) >= 0.5;
                    let text = RichText::new("SYNC").font(theme::small_font());
                    let button = ui.selectable_label(on, text);
                    let hint = "Follow the tempo, or run freely in Hz";
                    if button.on_hover_text(hint).clicked() {
                        params.change(sync, if on { 0.0 } else { 1.0 });
                    }
                    let menu = RichText::new("Shape").font(theme::small_font());
                    ui.menu_button(menu, |ui| {
                        for (i, name) in LFO_SHAPES.iter().enumerate() {
                            if ui.button(*name).clicked() {
                                matrix.set_shape(self.lfo, LfoShape::ready_made(i));
                                ui.close_menu();
                            }
                        }
                    });
                });
            });
            ui.horizontal(|ui| {
                let ids = ParamId::lfo(self.lfo);
                let synced = params.get(ids.sync) >= 0.5;
                let rate = if synced { ids.sync_rate } else { ids.rate };
                let (shape, phase) = (matrix.shape(self.lfo), sound.shared.lfo_phase(self.lfo));
                let gap = ui.spacing().item_spacing.x;
                // The first picture of a window can be narrower than it.
                let width = ui.available_width() - 2.0 * (KNOB_WIDTH + gap);
                let size = vec2(width.max(20.0), LFO_HEIGHT);
                let accent = theme::ACCENT_LFO;
                if let Some(new) = self.lfo_view.show(ui, size, &shape, phase, accent) {
                    matrix.set_shape(self.lfo, new);
                }
                knob(ui, sound, rate, accent);
                knob(ui, sound, ids.mode, accent);
            });
        });
    }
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

/// Names of sources of the same kind: a click shows one, dragging assigns it.
fn choose(ui: &mut Ui, kind: &str, sources: impl Iterator<Item = ModSource>, chosen: &mut usize) {
    for (i, source) in sources.enumerate() {
        let name = match i {
            0 => format!("{kind} 1"),
            i => (i + 1).to_string(),
        };
        if source_chip(ui, source, &name, i == *chosen).clicked() {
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
    editor: &mut TableEditor,
    sample: &mut SamplePanel,
    sound: &Sound,
    tables: &Tables,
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
    section(ui, |ui| {
        ui.horizontal(|ui| {
            switch(ui, params, id(OscParam::Enabled));
            kind_menu(ui, params, id(OscParam::Kind), kind, name, accent);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 3.0;
                ui.spacing_mut().button_padding.x = 3.0;
                if kind == 0 {
                    editor.choose_table(ui, params, shared, tables.library());
                } else {
                    sample.choose(ui, shared);
                }
            });
        });
        let size = vec2(ui.available_width(), WAVE_HEIGHT);
        if kind == 0 {
            wave.show(ui, size, sound, tables, &oscillators, which, accent);
        } else {
            sample.picture(ui, size, params, shared, kind == 2, accent);
        }
        for row in NUMBERS {
            ui.horizontal(|ui| {
                let gap = 4.0;
                ui.spacing_mut().item_spacing.x = gap;
                let count = row.len() as f32;
                let width = (ui.available_width() + gap) / count - gap;
                for param in row {
                    number(ui, sound, id(param), width, accent);
                }
            });
        }
        ui.horizontal(|ui| {
            ui.set_height(MENU_HEIGHT);
            let gap = ui.spacing().item_spacing.x;
            let width = ((ui.available_width() - gap) / 2.0).max(20.0);
            if kind != 0 {
                let width = if kind == 1 {
                    width
                } else {
                    (2.0 * width - gap) / 3.0
                };
                number(ui, sound, id(OscParam::Root), width, accent);
                if kind == 1 {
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
        let knobs = match kind {
            0 => KNOBS,
            1 => SAMPLE_KNOBS,
            _ => GRAIN_KNOBS,
        };
        ui.horizontal(|ui| {
            for param in knobs {
                knob(ui, sound, id(param), accent);
            }
        });
    });
}

/// The name of an oscillator; a click chooses what it plays.
fn kind_menu(
    ui: &mut Ui,
    params: &dyn ParamAccess,
    id: ParamId,
    chosen: usize,
    name: &str,
    accent: Color32,
) {
    let text = RichText::new(format!("{name} ⏷")).font(theme::title_font());
    ui.menu_button(text.color(accent), |ui| {
        for (i, kind) in OSCILLATOR_KINDS.iter().enumerate() {
            if ui.selectable_label(i == chosen, *kind).clicked() {
                params.change(id, id.spec().curve.position(i as f32));
                ui.close_menu();
            }
        }
    })
    .response
    .on_hover_text("Wavetable, a recording, or a recording cut into grains");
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
    panel().show(ui, |ui| {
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
    use egui::{Context, Pos2, RawInput, Rect};
    use soundify_dsp::factory_library;
    use soundify_model::ParamStore;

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
                    egui::CentralPanel::default()
                        .show(ctx, |ui| editor.show(ui, &params, &shared, |_| {}));
                });
            }
        }
    }
}
