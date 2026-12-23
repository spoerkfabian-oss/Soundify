//! Soundify as VST3 and CLAP plugin.

mod params;
mod stay_loaded;
mod window;

use std::sync::Arc;

use nih_plug::prelude::*;
use nih_plug_egui::{create_egui_editor, egui};
use soundify_dsp::factory_library;
use soundify_model::{Instrument, SharedState};
use soundify_ui::{theme, Editor as Screen};

use params::{HostParams, SynthParams};

/// The plugin.
pub struct Soundify {
    params: Arc<SynthParams>,
    shared: Arc<SharedState>,
    /// Made in `initialize`, when the sample rate is known.
    instrument: Option<Instrument>,
}

impl Default for Soundify {
    fn default() -> Self {
        let shared = Arc::new(SharedState::default());
        Self {
            params: Arc::new(SynthParams::new(shared.clone())),
            shared,
            instrument: None,
        }
    }
}

impl Plugin for Soundify {
    const NAME: &'static str = "Soundify";
    const VENDOR: &'static str = "Soundify";
    const URL: &'static str = env!("CARGO_PKG_REPOSITORY");
    const EMAIL: &'static str = "";
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");

    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[AudioIOLayout {
        main_input_channels: None,
        main_output_channels: NonZeroU32::new(2),
        ..AudioIOLayout::const_default()
    }];
    // More than notes: the pitch wheel and the sustain pedal.
    const MIDI_INPUT: MidiConfig = MidiConfig::MidiCCs;
    const SAMPLE_ACCURATE_AUTOMATION: bool = true;

    type SysExMessage = ();
    type BackgroundTask = ();

    fn params(&self) -> Arc<dyn Params> {
        self.params.clone()
    }

    fn filter_state(state: &mut PluginState) {
        params::add_missing(state);
    }

    fn editor(&mut self, _async_executor: AsyncExecutor<Self>) -> Option<Box<dyn Editor>> {
        stay_loaded::stay_loaded();
        let (params, shared) = (self.params.clone(), self.shared.clone());
        let editor = create_egui_editor(
            self.params.window.clone(),
            Screen::new(false, factory_library()),
            |ctx, _| theme::apply(ctx),
            move |ctx, setter, screen| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let access = HostParams {
                        params: &params,
                        setter,
                    };
                    screen.show(ui, &access, &shared, |_| {});
                });
            },
        )?;
        Some(Box::new(window::TidyEditor::new(
            editor,
            self.params.clone(),
            self.shared.clone(),
        )))
    }

    fn initialize(
        &mut self,
        _layout: &AudioIOLayout,
        buffer: &BufferConfig,
        _context: &mut impl InitContext<Self>,
    ) -> bool {
        self.instrument = Some(Instrument::new(buffer.sample_rate, self.shared.clone()));
        true
    }

    fn reset(&mut self) {
        if let Some(instrument) = &mut self.instrument {
            instrument.reset();
        }
    }

    fn process(
        &mut self,
        buffer: &mut Buffer,
        _aux: &mut AuxiliaryBuffers,
        context: &mut impl ProcessContext<Self>,
    ) -> ProcessStatus {
        let (Some(instrument), [left, right]) = (&mut self.instrument, buffer.as_slice()) else {
            return ProcessStatus::Error("not initialized for stereo");
        };
        instrument.begin_block(self.params.patch(), self.params.window.is_open());
        let samples = left.len().min(right.len());
        let mut done = 0;
        while let Some(event) = context.next_event() {
            let at = (event.timing() as usize).clamp(done, samples);
            instrument.process(&mut left[done..at], &mut right[done..at]);
            done = at;
            match event {
                NoteEvent::NoteOn { note, velocity, .. } => instrument.note_on(note, velocity),
                NoteEvent::NoteOff { note, .. } | NoteEvent::Choke { note, .. } => {
                    // CLAP's "all notes" (-1) arrives as 255.
                    if note > 127 {
                        instrument.release_all();
                    } else {
                        instrument.note_off(note);
                    }
                }
                // The centre is 0.5.
                NoteEvent::MidiPitchBend { value, .. } => {
                    instrument.set_pitch_bend(2.0 * value - 1.0);
                }
                NoteEvent::MidiCC { cc, value, .. } => match cc {
                    control_change::DAMPER_PEDAL => instrument.set_pedal(value >= 0.5),
                    control_change::ALL_SOUND_OFF | control_change::ALL_NOTES_OFF => {
                        instrument.release_all();
                    }
                    _ => {}
                },
                _ => {}
            }
        }
        instrument.process(&mut left[done..samples], &mut right[done..samples]);
        // Notes can start from the plugin's own keyboard at any time.
        ProcessStatus::KeepAlive
    }
}

impl ClapPlugin for Soundify {
    const CLAP_ID: &'static str = "org.soundify.synth";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Wavetable synthesizer");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[
        ClapFeature::Instrument,
        ClapFeature::Synthesizer,
        ClapFeature::Stereo,
    ];
}

impl Vst3Plugin for Soundify {
    // DAW projects refer to the plugin by this id and `CLAP_ID`: never change them.
    const VST3_CLASS_ID: [u8; 16] = *b"SoundifyWavetabl";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] =
        &[Vst3SubCategory::Instrument, Vst3SubCategory::Synth];
}

nih_export_clap!(Soundify);
nih_export_vst3!(Soundify);
