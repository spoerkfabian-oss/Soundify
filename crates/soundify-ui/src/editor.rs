//! The main screen: header, all sound sources, envelope and keyboard.

use egui::{vec2, Color32, Frame, Margin, RichText, Ui, Vec2};
use std::sync::Arc;

use soundify_dsp::{Tables, Wavetable};
use soundify_model::{patch, OscParam, Oscillator, ParamAccess, ParamId, SharedState};

use crate::envelope_view::envelope_view;
use crate::filter_panel::{choose_type, filter_panel};
use crate::keyboard::Keyboard;
use crate::knob::knob;
use crate::meter::Meter;
use crate::table_editor::TableEditor;
use crate::theme;
use crate::wave_view::WaveView;

/// Size the screen is made for, in points.
pub const EDITOR_SIZE: Vec2 = vec2(1180.0, 668.0);

/// Width of the filter section; the oscillators share the rest.
const FILTER_WIDTH: f32 = 252.0;
const WAVE_HEIGHT: f32 = 128.0;
const ENVELOPE_VIEW: Vec2 = vec2(205.0, 70.0);
const KEYBOARD_HEIGHT: f32 = 72.0;
const KNOB_ROWS: [&[OscParam]; 2] = [
    &[
        OscParam::Position,
        OscParam::Warp,
        OscParam::WarpAmount,
        OscParam::Octave,
        OscParam::Semitones,
        OscParam::Fine,
    ],
    &[
        OscParam::Unison,
        OscParam::Detune,
        OscParam::Blend,
        OscParam::Width,
        OscParam::Pan,
        OscParam::Level,
    ],
];
const SUB: [ParamId; 3] = [ParamId::SUB_SHAPE, ParamId::SUB_OCTAVE, ParamId::SUB_LEVEL];
const NOISE: [ParamId; 2] = [ParamId::NOISE_KIND, ParamId::NOISE_LEVEL];
const ENVELOPE: [ParamId; 4] = [
    ParamId::AMP_ATTACK,
    ParamId::AMP_DECAY,
    ParamId::AMP_SUSTAIN,
    ParamId::AMP_RELEASE,
];

/// What the screen remembers that is not part of the sound.
#[derive(Debug)]
pub struct Editor {
    tables: Tables,
    waves: [WaveView; 2],
    table_editors: [TableEditor; 2],
    keyboard: Keyboard,
    meter: Meter,
    hint: &'static str,
}

impl Editor {
    /// `computer_keys`: whether letters on the computer keyboard play notes. Only for
    /// windows that are told when they lose the focus; otherwise notes would hang.
    /// `library` are the built-in wavetables.
    pub fn new(computer_keys: bool, library: Arc<[Wavetable]>) -> Self {
        Self {
            tables: Tables::new(library),
            table_editors: [Oscillator::A, Oscillator::B].map(TableEditor::new),
            waves: Default::default(),
            keyboard: Keyboard::new(computer_keys),
            meter: Meter::default(),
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
        self.header(ui, params, shared, extra);
        // The DAW can change them too, when it loads a project.
        if self.tables.set_own(&shared.own_tables().playable()) {
            self.waves.iter_mut().for_each(WaveView::refresh);
        }
        for editor in &mut self.table_editors {
            editor.show(ui.ctx(), params, shared, self.tables.library());
        }
        ui.horizontal_top(|ui| {
            let gap = ui.spacing().item_spacing.x;
            let width = (ui.available_width() - FILTER_WIDTH) / 2.0 - gap;
            let top_down = egui::Layout::top_down(egui::Align::Min);
            for (wave, editor) in self.waves.iter_mut().zip(&mut self.table_editors) {
                ui.allocate_ui_with_layout(vec2(width, 0.0), top_down, |ui| {
                    oscillator(ui, wave, editor, params, shared, &self.tables);
                });
            }
            ui.allocate_ui_with_layout(vec2(FILTER_WIDTH, 0.0), top_down, |ui| {
                filter(ui, params);
            });
        });
        ui.horizontal_top(|ui| {
            small_source(
                ui,
                params,
                "SUB",
                theme::ACCENT_SUB,
                ParamId::SUB_ENABLED,
                &SUB,
            );
            let accent = theme::ACCENT_NOISE;
            small_source(ui, params, "NOISE", accent, ParamId::NOISE_ENABLED, &NOISE);
            envelope(ui, params);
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

    fn header(
        &mut self,
        ui: &mut Ui,
        params: &dyn ParamAccess,
        shared: &SharedState,
        extra: impl FnOnce(&mut Ui),
    ) {
        ui.horizontal(|ui| {
            ui.label(RichText::new("SOUNDIFY").size(22.0).strong());
            ui.add_space(12.0);
            let running = shared.self_test_is_running();
            let text = if running { "⏹ Stop" } else { "▶ Self-test" };
            let button = egui::Button::new(RichText::new(text).font(theme::title_font()))
                .min_size(vec2(96.0, 28.0));
            if ui
                .add(button)
                .on_hover_text("Plays a short phrase with the current sound: bass, arpeggio, very high notes, chord")
                .clicked()
            {
                shared.click_self_test();
            }
            extra(ui);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                knob(ui, params, ParamId::MASTER, theme::ACCENT_MAIN);
                knob(ui, params, ParamId::BEND_RANGE, theme::ACCENT_MAIN);
                let layout = egui::Layout::top_down(egui::Align::Min);
                ui.allocate_ui_with_layout(vec2(140.0, 74.0), layout, |ui| {
                    ui.add_space(20.0);
                    self.meter.show(ui, vec2(140.0, 10.0), shared.take_peak());
                    ui.label(
                        RichText::new(format!("Voices: {}", shared.voices()))
                            .font(theme::small_font())
                            .color(theme::TEXT_DIM),
                    );
                });
            });
        });
    }
}

fn panel() -> Frame {
    Frame::new()
        .fill(theme::PANEL)
        .corner_radius(6.0)
        .inner_margin(Margin::same(10))
}

/// A panel over the whole available width.
fn section(ui: &mut Ui, content: impl FnOnce(&mut Ui)) {
    panel().show(ui, |ui| {
        ui.set_width(ui.available_width());
        content(ui);
    });
}

fn title(ui: &mut Ui, text: &str, color: Color32) {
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
    params: &dyn ParamAccess,
    shared: &SharedState,
    tables: &Tables,
) {
    let which = editor.oscillator();
    let id = |p| ParamId::osc(which, p);
    let (name, accent) = match which {
        Oscillator::A => ("OSC A", theme::ACCENT_A),
        Oscillator::B => ("OSC B", theme::ACCENT_B),
    };
    let on = params.get(id(OscParam::Enabled)) >= 0.5;
    let accent = if on { accent } else { theme::TEXT_DIM };
    section(ui, |ui| {
        ui.horizontal(|ui| {
            switch(ui, params, id(OscParam::Enabled));
            title(ui, name, accent);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                editor.choose_table(ui, params, shared, tables.library());
            });
        });
        let size = vec2(ui.available_width(), WAVE_HEIGHT);
        let oscillators = patch(|id| params.get(id)).oscillators;
        wave.show(ui, size, tables, &oscillators, which as usize, accent);
        for row in KNOB_ROWS {
            ui.columns(row.len(), |columns| {
                for (column, param) in columns.iter_mut().zip(row) {
                    column.vertical_centered(|ui| knob(ui, params, id(*param), accent));
                }
            });
        }
    });
}

fn filter(ui: &mut Ui, params: &dyn ParamAccess) {
    let on = params.get(ParamId::FILTER_ENABLED) >= 0.5;
    let accent = if on {
        theme::ACCENT_FILTER
    } else {
        theme::TEXT_DIM
    };
    section(ui, |ui| {
        ui.horizontal(|ui| {
            switch(ui, params, ParamId::FILTER_ENABLED);
            title(ui, "FILTER", accent);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                choose_type(ui, params);
            });
        });
        filter_panel(ui, params, WAVE_HEIGHT, accent);
    });
}

/// Checkbox that switches a section on or off.
fn switch(ui: &mut Ui, params: &dyn ParamAccess, id: ParamId) {
    let mut on = params.get(id) >= 0.5;
    let response = ui.checkbox(&mut on, "");
    if response.on_hover_text("Switch on or off").changed() {
        params.change(id, if on { 1.0 } else { 0.0 });
    }
}

/// A sound source that needs only a switch and a few knobs.
fn small_source(
    ui: &mut Ui,
    params: &dyn ParamAccess,
    name: &str,
    accent: Color32,
    enabled: ParamId,
    knobs: &[ParamId],
) {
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
                    knob(ui, params, *id, accent);
                }
            });
        });
    });
}

fn envelope(ui: &mut Ui, params: &dyn ParamAccess) {
    section(ui, |ui| {
        ui.vertical(|ui| {
            ui.horizontal(|ui| {
                // As high as the titles with a switch next to them.
                ui.set_min_height(ui.spacing().interact_size.y);
                title(ui, "AMP ENVELOPE", theme::ACCENT_ENV);
            });
            ui.horizontal(|ui| {
                let settings = patch(|id| params.get(id)).amp_envelope;
                envelope_view(ui, ENVELOPE_VIEW, &settings, theme::ACCENT_ENV);
                for id in ENVELOPE {
                    knob(ui, params, id, theme::ACCENT_ENV);
                }
            });
        });
    });
}
