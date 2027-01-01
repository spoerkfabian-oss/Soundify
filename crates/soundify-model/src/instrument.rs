//! The engine together with its connection to the interface. This is what the app's audio
//! callback and the plugin run.

use std::sync::Arc;

use soundify_dsp::{
    factory_library, Engine, Modulation, OwnInstruments, OwnSamples, OwnSounds, OwnWavetables,
    Room, Transport,
};
use triple_buffer::Output;

use crate::clip_store::Clips;
use crate::matrix::Assigned;
use crate::midi::{MidiFollower, MidiMessage};
use crate::params::{adjust, arpeggiator, patch, sequencer, set_sources, ParamId};
use crate::shared::{Keys, SharedState};

/// Velocity of notes played on screen or with the computer keyboard.
const KEY_VELOCITY: f32 = 0.8;

/// Engine plus on-screen keys, self-test button and meters. All methods except
/// [`Instrument::new`] are real-time safe.
#[derive(Debug)]
pub struct Instrument {
    engine: Engine,
    shared: Arc<SharedState>,
    own_tables: Output<OwnWavetables>,
    matrix: Output<Assigned>,
    modulation: Modulation,
    samples: Output<OwnSamples>,
    instruments: Output<OwnInstruments>,
    room: Output<Option<Arc<Room>>>,
    clips: Output<Clips>,
    /// The engine does not have the newest of these three yet.
    own_sounds_wait: bool,
    /// On-screen keys that sound at the moment.
    playing: Keys,
    keyboards: MidiFollower,
}

fn notes(keys: Keys) -> impl Iterator<Item = u8> {
    (0..128).filter(move |n| keys >> n & 1 == 1)
}

impl Instrument {
    /// Creates a silent instrument with the start sound. Allocates; the first call of the
    /// program also builds the wavetables.
    pub fn new(sample_rate: f32, shared: Arc<SharedState>) -> Self {
        let patch = patch(|id| id.spec().default);
        shared.scope().set_rate(sample_rate);
        Self {
            engine: Engine::new(factory_library(), sample_rate, patch),
            own_tables: shared.own_tables().connect(),
            samples: shared.own_samples().connect(),
            instruments: shared.instruments().connect(),
            room: shared.room().connect(sample_rate),
            clips: shared.clips().connect(),
            own_sounds_wait: true,
            matrix: shared.matrix().connect(),
            modulation: Modulation {
                adjust,
                ..Modulation::default()
            },
            keyboards: MidiFollower::new(shared.midi()),
            shared,
            playing: 0,
        }
    }

    /// Call before the notes and samples of a block: applies the settings and the input
    /// from the interface. `position` returns knob positions, `transport` comes from the DAW
    /// if there is one. `interface_open` is false when no window exists; keys that were
    /// down when it closed are then released.
    pub fn begin_block(
        &mut self,
        position: impl Fn(ParamId) -> f32,
        transport: Option<Transport>,
        interface_open: bool,
    ) {
        soundify_profiling::zone!("Apply input");
        self.engine.set_voice_limit(self.shared.rules().voices());
        self.engine.set_wheel_vibrato(self.shared.rules().vibrato());
        self.engine.set_patch(patch(&position));
        let assigned = self.matrix.read();
        self.modulation.routes = assigned.routes(&position);
        set_sources(&mut self.modulation, &position);
        for (lfo, shape) in self.modulation.lfos.iter_mut().zip(&assigned.shapes) {
            lfo.shape = *shape;
        }
        self.engine.set_modulation(self.modulation);
        self.engine.set_arpeggiator(arpeggiator(&position));
        let (mut settings, pattern) = sequencer(&position);
        settings.running = self.shared.clip_runs();
        self.engine.set_sequencer(settings);
        let clip = self.clips.read().get(pattern);
        self.engine.set_clip(clip.unwrap_or(&None));
        self.engine.set_transport(transport.unwrap_or(Transport {
            tempo: self.shared.tempo(),
            beat: None,
        }));
        self.own_sounds_wait |= self.own_tables.update();
        self.own_sounds_wait |= self.samples.update();
        self.own_sounds_wait |= self.instruments.update();
        if self.own_sounds_wait {
            self.own_sounds_wait = !self.engine.set_own_sounds(OwnSounds {
                tables: Some(self.own_tables.output_buffer()),
                samples: Some(self.samples.output_buffer()),
                instruments: Some(self.instruments.output_buffer()),
            });
        }
        self.engine.set_room(self.room.read());
        if !interface_open {
            // Forget them for good, or they would sound again when the window reopens.
            self.shared.release_keys();
        }
        let (held, tapped) = self.shared.take_keys();
        let pressed = tapped | held & !self.playing;
        // A key tapped and already released is let go in the next block, or it would end
        // before it sounded.
        let released = self.playing & !held & !tapped;
        notes(released).for_each(|n| self.engine.note_off(n));
        notes(pressed).for_each(|n| self.engine.note_on(n, KEY_VELOCITY));
        self.playing = self.playing & !released | pressed;
        self.keyboards.follow(self.shared.midi(), &mut self.engine);
        if self.shared.take_self_test_click() {
            if self.engine.self_test_is_running() {
                self.engine.stop_self_test();
            } else {
                self.engine.start_self_test();
            }
        }
    }

    /// Starts a note from MIDI. `velocity` is 0 to 1.
    pub fn note_on(&mut self, note: u8, velocity: f32) {
        self.engine.note_on(note, velocity);
    }

    /// Releases a note from MIDI.
    pub fn note_off(&mut self, note: u8) {
        self.engine.note_off(note);
    }

    /// Releases a note from MIDI even if the sustain pedal is down.
    pub fn cut_off(&mut self, note: u8) {
        self.engine.cut_off(note);
    }

    /// Applies a MIDI message from a DAW.
    pub fn midi(&mut self, message: MidiMessage) {
        let engine = &mut self.engine;
        match message {
            MidiMessage::NoteOn { note, velocity } => {
                engine.note_on(note, f32::from(velocity) / 127.0);
            }
            MidiMessage::NoteOff { note } => engine.note_off(note),
            MidiMessage::PitchBend(bend) => engine.set_pitch_bend(bend),
            MidiMessage::ModWheel(wheel) => engine.set_mod_wheel(wheel),
            MidiMessage::Pressure(pressure) => engine.set_pressure(pressure),
            MidiMessage::Sustain(down) => engine.set_sustain(down),
            MidiMessage::AllNotesOff => engine.release_all(),
            MidiMessage::ResetControllers => {
                engine.set_pitch_bend(0.0);
                engine.set_mod_wheel(0.0);
                engine.set_pressure(0.0);
                engine.set_sustain(false);
            }
        }
    }

    /// Releases all notes, for example when a DAW asks for silence.
    pub fn release_all(&mut self) {
        self.engine.release_all();
    }

    /// Renders samples, overwriting both buffers.
    pub fn process(&mut self, left: &mut [f32], right: &mut [f32]) {
        self.engine.process(left, right);
        self.shared.scope().write(left, right);
        self.shared.report_key(self.engine.last_key());
        self.shared.report_notes(self.engine.held_notes());
        self.shared.report_arp_step(self.engine.arpeggiator_step());
        self.shared.report_clip_place(self.engine.sequencer_place());
        let state = self.engine.modulation_state();
        self.shared.report_lfos(state);
        let assigned = self.matrix.output_buffer();
        for (i, assignment) in assigned.active.iter().enumerate() {
            if let Some(a) = assignment {
                let position = state.and_then(|s| s.positions.get(i).copied());
                self.shared.report_position(a.target, position);
            }
        }
        soundify_profiling::counter!("Voices", self.engine.active_voices() as f64);
        let peak = left
            .iter()
            .chain(right.iter())
            .fold(0.0_f32, |p, s| p.max(s.abs()));
        self.shared.report(
            peak,
            self.engine.active_voices(),
            self.engine.self_test_is_running(),
        );
    }

    /// Silences everything at once.
    pub fn reset(&mut self) {
        self.engine.reset();
        self.keyboards.engine_was_reset();
        self.playing = 0;
        self.shared.report_notes(0);
        self.shared.report(0.0, 0, false);
    }
}

impl Drop for Instrument {
    /// Without a sound device no block follows that could take the lights off the keys.
    fn drop(&mut self) {
        self.shared.report_notes(0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{OscParam, Oscillator, OwnTable, ParamId};
    use soundify_dsp::{Clip, ClipNote};

    fn block(i: &mut Instrument, open: bool) -> f32 {
        let (mut l, mut r) = ([0.0; 256], [0.0; 256]);
        i.begin_block(|id| id.spec().default, None, open);
        i.process(&mut l, &mut r);
        l.iter().fold(0.0, |p, s| p.max(s.abs()))
    }

    fn setup() -> (Instrument, Arc<SharedState>) {
        let shared = Arc::new(SharedState::default());
        (Instrument::new(48_000.0, shared.clone()), shared)
    }

    #[test]
    fn a_held_key_sounds_until_it_is_released() {
        let (mut i, shared) = setup();
        shared.set_keys(1 << 60, 1 << 60);
        for _ in 0..50 {
            assert!(block(&mut i, true) > 0.0);
        }
        assert_eq!(shared.voices(), 1);
        shared.set_keys(0, 0);
        for _ in 0..400 {
            block(&mut i, true);
        }
        assert_eq!(shared.voices(), 0);
    }

    #[test]
    fn notes_from_everywhere_are_shown_while_they_are_held() {
        let (mut i, shared) = setup();
        shared.set_keys(1 << 60, 1 << 60);
        i.note_on(127, 1.0);
        block(&mut i, true);
        assert_eq!(shared.sounding_keys(), 1 << 60 | 1 << 127);
        shared.set_keys(0, 0);
        block(&mut i, true);
        assert_eq!(shared.sounding_keys(), 1 << 127, "the first one fades out");
        i.reset();
        assert_eq!(shared.sounding_keys(), 0);
        shared.click_self_test();
        block(&mut i, true);
        assert_ne!(shared.sounding_keys(), 0, "a phrase lights up too");
        drop(i);
        assert_eq!(shared.sounding_keys(), 0, "the sound device is gone");
    }

    #[test]
    fn an_own_table_is_heard_also_by_a_later_instrument() {
        let play = |i: &mut Instrument| {
            i.note_on(60, 1.0);
            let own = |id: ParamId| {
                let own = ParamId::osc(Oscillator::A, OscParam::OwnTable);
                if id == own {
                    1.0
                } else {
                    id.spec().default
                }
            };
            let (mut l, mut r) = ([0.0; 256], [0.0; 256]);
            for _ in 0..4 {
                i.begin_block(own, None, false);
                i.process(&mut l, &mut r);
            }
            l.iter().fold(0.0_f32, |p, s| p.max(s.abs()))
        };
        let (mut first, shared) = setup();
        assert!(
            play(&mut first) > 0.0,
            "without one the built-in table plays"
        );
        let silent = OwnTable::new("silent", &[]);
        shared.own_tables().set(0, Some(Arc::new(silent)));
        assert_eq!(play(&mut first), 0.0);
        assert_eq!(play(&mut Instrument::new(48_000.0, shared)), 0.0);
    }

    #[test]
    fn a_tap_shorter_than_a_block_still_sounds() {
        let (mut i, shared) = setup();
        shared.set_keys(0, 1 << 60);
        assert!(block(&mut i, true) > 0.0);
        assert!(block(&mut i, true) > 0.0);
        for _ in 0..400 {
            block(&mut i, true);
        }
        assert_eq!(shared.voices(), 0);
    }

    #[test]
    fn closing_the_window_releases_its_keys() {
        let (mut i, shared) = setup();
        shared.set_keys(1 << 60, 1 << 60);
        block(&mut i, true);
        for _ in 0..400 {
            block(&mut i, false);
        }
        assert_eq!(shared.voices(), 0);
        block(&mut i, true);
        assert_eq!(shared.voices(), 0, "reopened without a key down");
    }

    #[test]
    fn a_key_starts_the_chosen_pattern() {
        let (mut i, shared) = setup();
        let note = |start, note| ClipNote {
            start,
            length: 0.5,
            note,
            velocity: 1.0,
            chance: 1.0,
        };
        let clip = Clip::new(vec![note(0.0, 60), note(0.0, 64), note(0.0, 67)], 4);
        shared.clips().set(1, Arc::new(clip));
        let p = ParamId::sequencer();
        let mut play = |pattern: f32, by_itself: f32| {
            let position = |id: ParamId| match id {
                _ if id == p.enabled => 1.0,
                _ if id == p.pattern => id.spec().curve.position(pattern),
                _ if id == p.start => by_itself,
                _ => id.spec().default,
            };
            let (mut l, mut r) = ([0.0; 256], [0.0; 256]);
            i.begin_block(position, None, false);
            i.note_on(62, 1.0);
            i.begin_block(position, None, false);
            i.process(&mut l, &mut r);
            let voices = shared.voices();
            i.reset();
            (voices, shared.clip_place().is_some())
        };
        assert_eq!(play(1.0, 0.0), (1, false), "an empty one: the key as usual");
        assert_eq!(play(2.0, 0.0), (3, true));
        assert_eq!(play(2.0, 1.0), (1, false));
        shared.set_clip_runs(true);
        assert_eq!(play(2.0, 1.0), (4, true));
    }

    #[test]
    fn the_self_test_button_starts_and_stops() {
        let (mut i, shared) = setup();
        shared.click_self_test();
        assert!(block(&mut i, true) > 0.0);
        assert!(shared.self_test_is_running());
        shared.click_self_test();
        block(&mut i, true);
        assert!(!shared.self_test_is_running());
    }
}
