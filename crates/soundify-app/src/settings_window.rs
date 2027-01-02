//! The settings window with its pages.

use std::sync::mpsc::{channel, Receiver};

use eframe::egui::{self, vec2, RichText, Ui};
use soundify_dsp::MAX_VOICES;
use soundify_files::{instruments_folder, show_folder, PresetFolder};
use soundify_model::{SharedState, Touch};
use soundify_services::audio::{output_devices, OutputDevice};
use soundify_services::settings::{default_file, Settings};
use soundify_ui::{theme, Editor};

use crate::midi_button::MidiButton;
use crate::monitor::Monitor;
use crate::sound::Sound;

const SIZE: egui::Vec2 = vec2(660.0, 350.0);
/// Width of the names in front of the settings.
const NAMES: f32 = 130.0;
const RATES: [u32; 6] = [44_100, 48_000, 88_200, 96_000, 176_400, 192_000];
/// Windows fills the store every 10 ms, so that a small one would change nothing.
const BLOCKS: &[u32] = if cfg!(windows) {
    &[1_024, 2_048, 4_096]
} else {
    &[64, 128, 256, 512, 1_024, 2_048]
};
/// Written by `cargo xtask licences`.
const LICENCES: &str = include_str!("../../../THIRD-PARTY.txt");
/// A pause that nobody waits for.
const NEVER: f32 = 1.0e6;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Page {
    Sound,
    Midi,
    Look,
    Files,
    Licences,
}

impl Page {
    const ALL: [(Self, &'static str); 5] = [
        (Self::Sound, "Sound"),
        (Self::Midi, "MIDI"),
        (Self::Look, "Look"),
        (Self::Files, "Files and updates"),
        (Self::Licences, "Licences"),
    ];
}

/// The parts of the app that settings change.
pub struct Parts<'a> {
    pub sound: &'a mut Sound,
    pub midi: &'a mut MidiButton,
    pub monitor: &'a mut Monitor,
    pub editor: &'a mut Editor,
    pub shared: &'a SharedState,
}

/// The settings and the window that changes them.
pub struct SettingsWindow {
    /// The connections of MIDI controls that are in the settings.
    midi_knobs_revision: u64,
    settings: Settings,
    open: bool,
    page: Page,
    /// What went wrong last.
    problem: Option<String>,
    devices: Vec<OutputDevice>,
    /// Another thread looks for devices.
    looking: Option<Receiver<Vec<OutputDevice>>>,
}

impl SettingsWindow {
    /// Applies the settings to what plays; the other parts take them when they are created.
    pub fn new(ctx: &egui::Context, settings: Settings, shared: &SharedState) -> Self {
        let rules = shared.rules();
        rules.set_voices(settings.voices.unwrap_or(MAX_VOICES));
        rules.set_vibrato(settings.vibrato);
        rules.set_channel(settings.midi_channel);
        let touch = Touch::ALL.into_iter().find(|t| t.name() == settings.touch);
        rules.set_touch(touch.unwrap_or_default());
        shared.midi_knobs().load(&settings.midi_knobs);
        show_hints(ctx, settings.hints);
        Self {
            midi_knobs_revision: shared.midi_knobs().revision(),
            settings,
            open: false,
            page: Page::Sound,
            problem: None,
            devices: Vec::new(),
            looking: None,
        }
    }

    /// Whether the system draws the title bar.
    pub fn system_frame(&self) -> bool {
        self.settings.system_frame
    }

    /// Keeps the size of the window for the next start.
    pub fn remember_window(&mut self, size: egui::Vec2) {
        let size = size.round();
        self.settings.window = Some((size.x as u32, size.y as u32));
    }

    /// Writes the settings.
    pub fn save(&mut self) {
        let saved = default_file().map(|f| self.settings.save(&f));
        self.problem = match saved {
            Some(Err(problem)) => Some(format!("The settings could not be saved: {problem}")),
            _ => None,
        };
    }

    /// The MIDI button was clicked.
    pub fn switch_midi(&mut self, midi: &mut MidiButton) {
        self.settings.midi = !midi.is_on();
        midi.switch(self.settings.midi);
        self.save();
    }

    /// Saves the connections of MIDI controls after a change.
    pub fn keep_midi_knobs(&mut self, shared: &SharedState) {
        let revision = shared.midi_knobs().revision();
        if revision != self.midi_knobs_revision {
            self.midi_knobs_revision = revision;
            self.settings.midi_knobs = shared.midi_knobs().save();
            self.save();
        }
    }

    /// Draws the button that opens and closes the window.
    pub fn button(&mut self, ui: &mut Ui) {
        if ui.button("⚙").on_hover_text("Settings").clicked() {
            self.open = !self.open;
            if self.open {
                self.look_for_devices();
            }
        }
    }

    fn look_for_devices(&mut self) {
        let (sender, receiver) = channel();
        self.looking = Some(receiver);
        // Some systems take a second.
        std::thread::spawn(move || {
            soundify_profiling::register_thread("Sound outputs");
            soundify_profiling::zone!("List sound outputs");
            sender.send(output_devices())
        });
    }

    /// Draws the window if it is open.
    pub fn show(&mut self, ctx: &egui::Context, mut parts: Parts) {
        if !self.open {
            return;
        }
        if let Some(found) = self.looking.as_ref().and_then(|l| l.try_recv().ok()) {
            self.devices = found;
            self.looking = None;
        }
        let before = self.settings.clone();
        let mut open = true;
        egui::Window::new("Settings")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_pos(ctx.screen_rect().center() - 0.5 * SIZE)
            .fixed_size(SIZE)
            .show(ctx, |ui| {
                ui.set_min_size(SIZE);
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(130.0);
                        for (page, name) in Page::ALL {
                            let chosen = page == self.page;
                            let name = egui::SelectableLabel::new(chosen, name);
                            if ui.add_sized(vec2(126.0, 26.0), name).clicked() {
                                self.page = page;
                            }
                        }
                    });
                    ui.separator();
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 8.0;
                        if let Some(problem) = &self.problem {
                            ui.colored_label(theme::WARNING, problem);
                        }
                        match self.page {
                            Page::Sound => self.sound(ui, &mut parts),
                            Page::Midi => self.midi(ui, &mut parts),
                            Page::Look => self.look(ui, &mut parts),
                            Page::Files => self.files(ui, &mut parts),
                            Page::Licences => licences(ui),
                        }
                    });
                });
            });
        self.open = open;
        if self.settings != before {
            self.save();
        }
    }

    fn sound(&mut self, ui: &mut Ui, parts: &mut Parts) {
        let before = self.settings.output.clone();
        let output = &mut self.settings.output;
        row(ui, "Output", |ui| {
            let chosen = match &output.device {
                None => "The one of the system",
                Some(device) => &device.name,
            };
            let mut choice = None;
            egui::ComboBox::from_id_salt("output")
                .width(300.0)
                .truncate()
                .selected_text(chosen)
                .show_ui(ui, |ui| {
                    let system = output.device.is_none();
                    if ui
                        .selectable_label(system, "The one of the system")
                        .clicked()
                    {
                        choice = Some(None);
                    }
                    for device in &self.devices {
                        let chosen = output.device.as_ref() == Some(device);
                        if ui.selectable_label(chosen, &device.name).clicked() {
                            choice = Some(Some(device.clone()));
                        }
                    }
                    if self.looking.is_some() {
                        ui.weak("Looking for devices…");
                    }
                });
            if let Some(device) = choice {
                output.device = device;
            }
        });
        row(ui, "Sample rate", |ui| {
            let name = |rate: u32| format!("{:.1} kHz", f64::from(rate) / 1_000.0);
            choice(ui, "rate", &mut output.sample_rate, &RATES, name);
        });
        row(ui, "Block size", |ui| {
            let name = |block: u32| format!("{block} samples");
            choice(ui, "block", &mut output.block, BLOCKS, name);
            hint(
                ui,
                if cfg!(windows) {
                    "Large helps against crackling, but answers later"
                } else {
                    "Small answers faster, large stutters less"
                },
            );
        });
        if *output != before {
            parts.sound.set_wish(output.clone());
        }
        row(ui, "Playing now", |ui| {
            match parts.sound.status() {
                Ok(rate) => {
                    let mut text = format!("{:.1} kHz", f64::from(rate) / 1_000.0);
                    if let Some(block) = parts.sound.block() {
                        let ms = 1_000.0 * f64::from(block) / f64::from(rate.max(1));
                        text += &format!(", {block} samples ({ms:.1} ms)");
                    }
                    ui.label(text);
                }
                Err(problem) => {
                    ui.colored_label(theme::WARNING, problem);
                }
            }
            if ui.button("Try again").clicked() {
                parts.sound.reopen();
                self.look_for_devices();
            }
        });
        if !parts.sound.is_wanted_device() {
            let text = "The chosen output is missing or refuses. The one of the system plays.";
            ui.colored_label(theme::WARNING, text);
        }
        ui.separator();
        row(ui, "Notes at a time", |ui| {
            let mut voices = self.settings.voices.unwrap_or(MAX_VOICES).min(MAX_VOICES);
            if ui
                .add(egui::Slider::new(&mut voices, 1..=MAX_VOICES))
                .changed()
            {
                self.settings.voices = Some(voices);
                parts.shared.rules().set_voices(voices);
            }
            hint(ui, "Fewer help a slow computer");
        });
    }

    fn midi(&mut self, ui: &mut Ui, parts: &mut Parts) {
        let rules = parts.shared.rules();
        let mut on = parts.midi.is_on();
        if ui.checkbox(&mut on, "Listen to MIDI keyboards").changed() {
            self.settings.midi = on;
            parts.midi.switch(on);
        }
        if on {
            let devices = parts.midi.devices();
            let mut names: Vec<&String> = [&devices.open, &devices.refused, &devices.off]
                .into_iter()
                .flatten()
                .collect();
            names.sort();
            names.dedup();
            if names.is_empty() {
                hint(ui, "No keyboard found. Connect one, and it plays at once.");
            }
            egui::ScrollArea::vertical()
                .max_height(110.0)
                .show(ui, |ui| {
                    for name in names {
                        let mut wanted = !self.settings.midi_off.contains(name);
                        let text = if wanted && devices.refused.contains(name) {
                            format!("{name} (used by another program)")
                        } else {
                            name.clone()
                        };
                        if ui.checkbox(&mut wanted, text).changed() {
                            self.settings.midi_off.retain(|n| n != name);
                            if !wanted {
                                self.settings.midi_off.push(name.clone());
                            }
                            parts.midi.set_off(self.settings.midi_off.clone());
                        }
                    }
                });
        }
        ui.separator();
        row(ui, "Channel", |ui| {
            let channels: [u32; 16] = std::array::from_fn(|i| i as u32 + 1);
            let mut channel = self.settings.midi_channel.map(u32::from);
            let all = "All";
            choice_with(ui, "channel", &mut channel, &channels, all, |c| {
                c.to_string()
            });
            self.settings.midi_channel = channel.and_then(|c| u8::try_from(c).ok());
            rules.set_channel(self.settings.midi_channel);
        });
        row(ui, "Touch", |ui| {
            for touch in Touch::ALL {
                if ui
                    .selectable_label(rules.touch() == touch, touch.name())
                    .clicked()
                {
                    rules.set_touch(touch);
                    self.settings.touch = touch.name().into();
                }
            }
        });
        hint(ui, "Light: loud notes come easily. Heavy: they need force.");
        let vibrato = &mut self.settings.vibrato;
        if ui
            .checkbox(vibrato, "The mod wheel makes a vibrato")
            .changed()
        {
            rules.set_vibrato(*vibrato);
        }
        hint(
            ui,
            "What you assign to WHEEL moves in any case. In a DAW, the plugin always makes it.",
        );
        ui.separator();
        let knobs = parts.shared.midi_knobs();
        let connected = knobs.all();
        if connected.is_empty() {
            hint(
                ui,
                "Controls of your keyboard can turn knobs: right-click a knob and choose Learn MIDI control.",
            );
            return;
        }
        ui.label("Controls that turn knobs");
        egui::ScrollArea::vertical()
            .id_salt("connected controls")
            .max_height(110.0)
            .show(ui, |ui| {
                for (cc, id) in connected {
                    ui.horizontal(|ui| {
                        if ui.button("✖").on_hover_text("Remove").clicked() {
                            knobs.forget(cc);
                        }
                        ui.label(format!("{cc} ➡ {}", id.spec().name));
                    });
                }
            });
    }

    fn look(&mut self, ui: &mut Ui, parts: &mut Parts) {
        row(ui, "Waves", |ui| {
            for (flat, name) in [(false, "3D landscape"), (true, "2D line")] {
                if ui
                    .selectable_label(self.settings.flat_waves == flat, name)
                    .clicked()
                {
                    self.settings.flat_waves = flat;
                    parts.editor.set_flat_waves(flat);
                }
            }
        });
        hint(ui, "A click on a wave still changes that one.");
        if ui
            .checkbox(
                &mut self.settings.hints,
                "Explain controls when the mouse rests on them",
            )
            .changed()
        {
            show_hints(ui.ctx(), self.settings.hints);
        }
        let mut system = self.settings.system_frame;
        if ui
            .checkbox(&mut system, "Title bar of the system")
            .changed()
        {
            self.settings.system_frame = system;
            let ctx = ui.ctx();
            ctx.send_viewport_cmd(egui::ViewportCommand::Decorations(system));
            // Windows keeps the outer size, so that the title bar would hide a part of the
            // content.
            if !ui.input(|i| i.viewport().maximized.unwrap_or(false)) {
                let size = ctx.screen_rect().size();
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(size));
            }
        }
        hint(
            ui,
            "If moving or resizing the window does not work on your computer.",
        );
    }

    fn files(&mut self, ui: &mut Ui, parts: &mut Parts) {
        let presets = PresetFolder::usual().map(|f| f.presets());
        for (name, folder) in [
            ("My presets", presets),
            ("Downloaded instruments", instruments_folder()),
        ] {
            let Some(folder) = folder else {
                continue;
            };
            ui.horizontal(|ui| {
                ui.label(name);
                if ui.button("Show folder").clicked() {
                    self.problem = show_folder(&folder)
                        .err()
                        .map(|e| format!("The folder could not be opened: {e}"));
                }
            });
            hint(ui, &folder.display().to_string());
        }
        ui.separator();
        ui.checkbox(
            &mut self.settings.updates,
            "Look for updates when Soundify starts",
        );
        ui.separator();
        if let Some(problem) = parts.monitor.problem() {
            ui.colored_label(theme::WARNING, problem);
        }
        if parts.monitor.is_file() {
            ui.label("Timesaver: recording into a file until the app is closed");
            return;
        }
        if ui
            .checkbox(&mut self.settings.timesaver, "Let Timesaver watch")
            .changed()
        {
            parts.monitor.switch(self.settings.timesaver);
            if self.settings.timesaver {
                // So that its thread can join.
                parts.sound.reopen();
            }
        }
        hint(
            ui,
            "Timesaver finds stutters and crashes. If it is installed, it measures in the background. Soundify keeps the measurements on this computer.",
        );
        hint(ui, parts.monitor.state());
    }
}

/// Soundify's licence and those of everything inside it.
fn licences(ui: &mut Ui) {
    let font = egui::FontId::monospace(10.0);
    let height = ui.fonts(|f| f.row_height(&font));
    ui.spacing_mut().item_spacing.y = 0.0;
    let lines: Vec<_> = LICENCES.lines().collect();
    // Some lines are longer than the window is wide.
    egui::ScrollArea::both()
        .auto_shrink(false)
        .max_height(SIZE.y)
        .show_rows(ui, height, lines.len(), |ui, rows| {
            for line in lines.get(rows).unwrap_or_default() {
                let text = RichText::new(*line).font(font.clone());
                ui.add(egui::Label::new(text).extend());
            }
        });
}

fn show_hints(ctx: &egui::Context, on: bool) {
    let usual = egui::style::Interaction::default().tooltip_delay;
    ctx.all_styles_mut(|s| s.interaction.tooltip_delay = if on { usual } else { NEVER });
}

fn hint(ui: &mut Ui, text: &str) {
    let text = RichText::new(text).font(theme::small_font());
    ui.label(text.color(theme::TEXT_DIM));
}

/// A name and its setting.
fn row(ui: &mut Ui, name: &str, content: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        let (place, _) = ui.allocate_exact_size(vec2(NAMES, 22.0), egui::Sense::hover());
        ui.painter().text(
            place.left_center(),
            egui::Align2::LEFT_CENTER,
            name,
            egui::TextStyle::Body.resolve(ui.style()),
            theme::TEXT,
        );
        content(ui);
    });
}

fn choice(
    ui: &mut Ui,
    id: &str,
    chosen: &mut Option<u32>,
    all: &[u32],
    name: impl Fn(u32) -> String,
) {
    choice_with(ui, id, chosen, all, "As the device likes it", name);
}

/// A menu of numbers. `none` stands for no choice.
fn choice_with(
    ui: &mut Ui,
    id: &str,
    chosen: &mut Option<u32>,
    all: &[u32],
    none: &str,
    name: impl Fn(u32) -> String,
) {
    egui::ComboBox::from_id_salt(id)
        .width(160.0)
        .selected_text(chosen.map_or(none.to_owned(), &name))
        .show_ui(ui, |ui| {
            ui.selectable_value(chosen, None, none);
            for value in all {
                ui.selectable_value(chosen, Some(*value), name(*value));
            }
        });
}
