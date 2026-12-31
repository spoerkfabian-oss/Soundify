//! Soundify as VST3 and CLAP plugin.

mod params;
mod size;
mod stay_loaded;
mod window;

use std::sync::Arc;

use nih_plug::prelude::*;
use nih_plug_egui::{create_egui_editor, egui};
use soundify_dsp::{factory_library, Transport};
use soundify_model::{Instrument, MidiMessage, SharedState};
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
        shared
            .instruments()
            .set_loader(soundify_files::load_instrument);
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
        let size = Arc::new(size::WindowSize::default());
        let shown = size.clone();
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
                    screen.show(ui, &access, &shared);
                });
                shown.menu(ctx);
            },
        )?;
        Some(Box::new(window::TidyEditor::new(
            editor,
            self.params.clone(),
            self.shared.clone(),
            size,
        )))
    }

    fn initialize(
        &mut self,
        _layout: &AudioIOLayout,
        buffer: &BufferConfig,
        _context: &mut impl InitContext<Self>,
    ) -> bool {
        if buffer.process_mode == ProcessMode::Offline {
            // A song must not be exported before its instruments are there.
            self.shared.instruments().wait();
        }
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
        let transport = context.transport();
        let transport = Transport {
            tempo: transport.tempo.map_or(120.0, |tempo| tempo as f32),
            beat: transport.pos_beats().filter(|_| transport.playing),
        };
        let params = &self.params;
        let open = params.window.is_open();
        instrument.begin_block(|id| params.position(id), Some(transport), open);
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
                    } else if matches!(event, NoteEvent::Choke { .. }) {
                        instrument.cut_off(note);
                    } else {
                        instrument.note_off(note);
                    }
                }
                event => {
                    if let Some(message) = controller(&event) {
                        instrument.midi(message);
                    }
                }
            }
        }
        instrument.process(&mut left[done..samples], &mut right[done..samples]);
        // Notes can start from the plugin's own keyboard at any time.
        ProcessStatus::KeepAlive
    }
}

/// What pitch bend and controllers from the DAW mean.
fn controller(event: &NoteEvent<()>) -> Option<MidiMessage> {
    match *event {
        // 0 to 1, at rest in the middle.
        NoteEvent::MidiPitchBend { value, .. } if value.is_finite() => {
            Some(MidiMessage::PitchBend(value * 2.0 - 1.0))
        }
        NoteEvent::MidiChannelPressure { pressure, .. } if pressure.is_finite() => {
            Some(MidiMessage::Pressure(pressure))
        }
        NoteEvent::MidiCC { cc, value, .. } => MidiMessage::from_controller(cc, value),
        _ => None,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bend_and_controllers_of_the_daw_are_understood() {
        let bend = |value| {
            controller(&NoteEvent::MidiPitchBend {
                timing: 0,
                channel: 3,
                value,
            })
        };
        assert_eq!(bend(0.5), Some(MidiMessage::PitchBend(0.0)));
        assert_eq!(bend(1.0), Some(MidiMessage::PitchBend(1.0)));
        assert_eq!(bend(f32::NAN), None);
        let cc = |cc, value| {
            controller(&NoteEvent::MidiCC {
                timing: 0,
                channel: 0,
                cc,
                value,
            })
        };
        assert_eq!(cc(64, 1.0), Some(MidiMessage::Sustain(true)));
        assert_eq!(cc(64, 0.5), Some(MidiMessage::Sustain(false)));
        assert_eq!(cc(123, 0.0), Some(MidiMessage::AllNotesOff));
        assert_eq!(cc(20, 1.0), None);
    }
}
