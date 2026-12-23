//! The engine together with its connection to the interface. This is what the app's audio
//! callback and the plugin run.

use std::sync::Arc;

use soundify_dsp::{factory_library, Engine, OwnSampleSlot, OwnWavetables, Patch};
use triple_buffer::Output;

use crate::params::patch;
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
    /// The engine does not have the newest own tables yet.
    own_tables_wait: bool,
    own_sample: Output<OwnSampleSlot>,
    /// The same for the own sample.
    own_sample_waits: bool,
    /// On-screen keys that sound at the moment.
    playing: Keys,
    /// Pitch wheel and pedal of the app's MIDI keyboards as last applied.
    midi_controls: (f32, bool),
}

fn notes(keys: Keys) -> impl Iterator<Item = u8> {
    (0..128).filter(move |n| keys >> n & 1 == 1)
}

impl Instrument {
    /// Creates a silent instrument with the start sound. Allocates; the first call of the
    /// program also builds the wavetables.
    pub fn new(sample_rate: f32, shared: Arc<SharedState>) -> Self {
        let patch = patch(|id| id.spec().default);
        Self {
            engine: Engine::new(factory_library(), sample_rate, patch),
            own_tables: shared.own_tables().connect(),
            own_tables_wait: true,
            own_sample: shared.own_sample().connect(),
            own_sample_waits: true,
            shared,
            playing: 0,
            midi_controls: (0.0, false),
        }
    }

    /// Call before the notes and samples of a block: applies the settings and the input
    /// from the interface. `interface_open` is false when no window exists; keys that were
    /// down when it closed are then released.
    pub fn begin_block(&mut self, patch: Patch, interface_open: bool) {
        self.engine.set_patch(patch);
        self.own_tables_wait |= self.own_tables.update();
        if self.own_tables_wait {
            let newest = self.own_tables.output_buffer();
            self.own_tables_wait = !self.engine.set_own_tables(newest);
        }
        self.own_sample_waits |= self.own_sample.update();
        if self.own_sample_waits {
            let newest = self.own_sample.output_buffer();
            self.own_sample_waits = !self.engine.set_own_sample(newest);
        }
        if !interface_open {
            // Forget them for good, or they would sound again when the window reopens.
            self.shared.release_keys();
        }
        // Only changes: in a plugin they come from the DAW instead.
        let controls = self.shared.midi().controls();
        if controls != self.midi_controls {
            self.midi_controls = controls;
            self.engine.set_pitch_bend(controls.0);
            self.engine.set_pedal(controls.1);
        }
        let (screen_held, screen_tapped) = self.shared.take_keys();
        let (midi_held, midi_tapped) = self.shared.midi().take_keys();
        let (held, tapped) = (screen_held | midi_held, screen_tapped | midi_tapped);
        let from_midi = midi_held | midi_tapped;
        let pressed = tapped | held & !self.playing;
        // A key tapped and already released is let go in the next block, or it would end
        // before it sounded.
        let released = self.playing & !held & !tapped;
        notes(released).for_each(|n| self.engine.note_off(n));
        for note in notes(pressed) {
            let velocity = if from_midi >> note & 1 == 1 {
                self.shared.midi().velocity(note)
            } else {
                KEY_VELOCITY
            };
            self.engine.note_on(note, velocity);
        }
        self.playing = self.playing & !released | pressed;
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

    /// Moves the pitch wheel, -1 to 1.
    pub fn set_pitch_bend(&mut self, bend: f32) {
        self.engine.set_pitch_bend(bend);
    }

    /// Presses or lifts the sustain pedal.
    pub fn set_pedal(&mut self, down: bool) {
        self.engine.set_pedal(down);
    }

    /// Releases all notes, for example when a DAW asks for silence.
    pub fn release_all(&mut self) {
        self.engine.release_all();
    }

    /// Renders samples, overwriting both buffers.
    pub fn process(&mut self, left: &mut [f32], right: &mut [f32]) {
        self.engine.process(left, right);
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
        self.playing = 0;
        self.shared.report(0.0, 0, false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{OscParam, Oscillator, OwnTable, ParamId};

    fn block(i: &mut Instrument, open: bool) -> f32 {
        let (mut l, mut r) = ([0.0; 256], [0.0; 256]);
        i.begin_block(patch(|id| id.spec().default), open);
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
                i.begin_block(patch(own), false);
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
    fn a_midi_keyboard_plays_with_velocity_and_pedal() {
        let loudest = |velocity: u8| {
            let (mut i, shared) = setup();
            shared.midi().receive(&[0x90, 60, velocity]);
            (0..20).fold(0.0_f32, |p, _| p.max(block(&mut i, true)))
        };
        assert!(loudest(127) > 1.5 * loudest(60));
        let (mut i, shared) = setup();
        for message in [[0xB0, 64, 127], [0x90, 60, 100], [0x80, 60, 0]] {
            shared.midi().receive(&message);
        }
        for _ in 0..400 {
            block(&mut i, false);
        }
        assert_eq!(shared.voices(), 1, "held by the pedal");
        shared.midi().release_all();
        for _ in 0..400 {
            block(&mut i, false);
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
