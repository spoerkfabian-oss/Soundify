//! Exchange between the interface and the audio thread, apart from parameters.

use crate::clip_store::ClipStore;
use crate::instrument_store::InstrumentStore;
use crate::matrix::ModMatrix;
use crate::midi::MidiState;
use crate::midi_knobs::MidiKnobs;
use crate::own_room::RoomStore;
use crate::own_store::{OwnSamples, OwnTables};
use crate::params::ParamId;
use crate::player_rules::PlayerRules;
use crate::scope::Scope;
use soundify_dsp::{ModulationState, Transport, LFO_COUNT};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

/// A set of MIDI notes: bit `n` stands for note `n`.
pub type Keys = u128;

/// A [`Keys`] set in atomics.
#[derive(Debug, Default)]
struct AtomicKeys([AtomicU64; 2]);

impl AtomicKeys {
    fn halves(keys: Keys) -> [u64; 2] {
        [keys as u64, (keys >> 64) as u64]
    }

    fn join([low, high]: [u64; 2]) -> Keys {
        Keys::from(low) | Keys::from(high) << 64
    }

    fn store(&self, keys: Keys) {
        for (atomic, half) in self.0.iter().zip(Self::halves(keys)) {
            atomic.store(half, Ordering::Release);
        }
    }

    fn add(&self, keys: Keys) {
        for (atomic, half) in self.0.iter().zip(Self::halves(keys)) {
            atomic.fetch_or(half, Ordering::Release);
        }
    }

    fn load(&self) -> Keys {
        Self::join([0, 1].map(|i| self.0[i].load(Ordering::Acquire)))
    }

    fn take(&self) -> Keys {
        Self::join([0, 1].map(|i| self.0[i].swap(0, Ordering::AcqRel)))
    }
}

/// Shared by the interface and the audio thread. The on-screen keys are passed on as a state
/// ("these are down"), not as events, so no note can hang because a message got lost.
#[derive(Debug, Default)]
pub struct SharedState {
    held: AtomicKeys,
    /// Keys pressed since the audio thread last looked, so that short taps are not missed.
    tapped: AtomicKeys,
    /// Notes that are held in the engine, wherever they come from.
    sounding: AtomicKeys,
    self_test_clicked: AtomicBool,
    self_test_running: AtomicBool,
    /// Largest output level since the interface last looked (`f32` bits).
    peak: AtomicU32,
    voices: AtomicU32,
    own_tables: OwnTables,
    own_samples: OwnSamples,
    instruments: InstrumentStore,
    room: RoomStore,
    clips: ClipStore,
    /// The sequencer runs without a song. Not saved, or a project would sound when opened.
    clip_runs: AtomicBool,
    /// Place in the pattern plus 1 (`f32` bits), or 0 if it stands still.
    clip_place: AtomicU32,
    /// The key that was played last plus 1, or 0 for none yet.
    last_key: AtomicU32,
    midi: MidiState,
    /// Name of the preset and how often it changed.
    preset_name: Mutex<(String, u64)>,
    matrix: ModMatrix,
    /// Quarter notes per minute (`f32` bits), or 0 if nobody chose a tempo.
    tempo: AtomicU32,
    modulated: Modulated,
    /// The step of the arpeggiator that sounds, counted from 1; 0 for none.
    arp_step: AtomicU32,
    scope: Scope,
    rules: PlayerRules,
    midi_knobs: MidiKnobs,
}

/// Where the modulation of the newest note stands, as `f32` bits. NaN if there is none.
#[derive(Debug)]
struct Modulated {
    positions: [AtomicU32; ParamId::COUNT],
    lfo_phases: [AtomicU32; LFO_COUNT],
    lfo_values: [AtomicU32; LFO_COUNT],
}

impl Default for Modulated {
    fn default() -> Self {
        Self {
            positions: [const { AtomicU32::new(f32::NAN.to_bits()) }; ParamId::COUNT],
            lfo_phases: [const { AtomicU32::new(f32::NAN.to_bits()) }; LFO_COUNT],
            lfo_values: [const { AtomicU32::new(f32::NAN.to_bits()) }; LFO_COUNT],
        }
    }
}

impl SharedState {
    /// Which controls of MIDI keyboards turn which knobs.
    pub fn midi_knobs(&self) -> &MidiKnobs {
        &self.midi_knobs
    }

    /// How the app plays, whatever the sound is.
    pub fn rules(&self) -> &PlayerRules {
        &self.rules
    }

    /// The own wavetables. Not for the audio thread.
    pub fn own_tables(&self) -> &OwnTables {
        &self.own_tables
    }

    /// The recordings of the oscillators.
    pub fn own_samples(&self) -> &OwnSamples {
        &self.own_samples
    }

    /// The instruments of the oscillators. Not for the audio thread.
    pub fn instruments(&self) -> &InstrumentStore {
        &self.instruments
    }

    /// The room of the convolver.
    pub fn room(&self) -> &RoomStore {
        &self.room
    }

    /// The patterns of the sequencer. Not for the audio thread.
    pub fn clips(&self) -> &ClipStore {
        &self.clips
    }

    /// Whether the sequencer runs by itself without a song.
    pub fn clip_runs(&self) -> bool {
        self.clip_runs.load(Ordering::Relaxed)
    }

    /// Starts and stops the sequencer when it runs by itself.
    pub fn set_clip_runs(&self, runs: bool) {
        self.clip_runs.store(runs, Ordering::Relaxed);
    }

    /// Interface: place in the pattern in quarter notes, counted from its start, while it
    /// plays.
    pub fn clip_place(&self) -> Option<f32> {
        let place = f32::from_bits(self.clip_place.load(Ordering::Relaxed));
        // 0 stands for none, so places are kept one higher.
        (place >= 1.0).then_some(place - 1.0)
    }

    /// Audio thread: reports the place in the pattern.
    pub(crate) fn report_clip_place(&self, place: Option<f32>) {
        let bits = place.map_or(0.0, |p| p + 1.0).to_bits();
        self.clip_place.store(bits, Ordering::Relaxed);
    }

    /// Name of the preset that the sound comes from; empty if there is none.
    pub fn preset_name(&self) -> String {
        self.name().0.clone()
    }

    /// Changes the name of the preset.
    pub fn set_preset_name(&self, name: &str) {
        let mut state = self.name();
        if state.0 != name {
            *state = (name.to_owned(), state.1 + 1);
        }
    }

    fn name(&self) -> MutexGuard<'_, (String, u64)> {
        self.preset_name
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Grows with every change of the sound that is no parameter.
    pub fn revision(&self) -> u64 {
        [
            self.own_tables.revision(),
            self.own_samples.revision(),
            self.instruments.revision(),
            self.room.revision(),
            self.clips.revision(),
            self.matrix.revision(),
            self.name().1,
        ]
        .iter()
        .sum()
    }

    /// The sound as it is now, apart from the parameters: tables, recordings, instruments, room, modulation,
    /// patterns, tempo, mod wheel and the last key. Shares the large parts.
    pub fn copy_sound(&self) -> Self {
        let copy = Self::default();
        copy.take_sound(self);
        copy.set_tempo(self.tempo());
        copy.report_key(Some(self.last_key()));
        copy.midi.copy_wheel(&self.midi);
        copy
    }

    /// Takes over the sound of another state, apart from tempo and mod wheel.
    pub fn take_sound(&self, other: &Self) {
        self.instruments.copy_from(&other.instruments);
        self.take_small(other);
    }

    /// Like [`SharedState::copy_sound`], to go back to it later. Loads nothing, and without
    /// `large` it does not keep instruments in memory.
    pub(crate) fn remember(&self, large: bool) -> Self {
        let copy = Self::default();
        copy.set_tempo(self.tempo());
        copy.instruments.remember(&self.instruments, large);
        copy.take_small(self);
        copy
    }

    /// Everything but the instruments.
    fn take_small(&self, other: &Self) {
        self.own_tables.copy_from(&other.own_tables);
        self.own_samples.copy_from(&other.own_samples);
        self.room.copy_from(&other.room);
        // What was saved can be loaded; anything else is kept as it is.
        let _ = self.matrix.load(other.matrix.save().as_deref());
        self.clips.copy_from(&other.clips);
        self.set_preset_name(&other.preset_name());
    }

    /// The key that was played last; C4 at the start.
    pub fn last_key(&self) -> u8 {
        match self.last_key.load(Ordering::Relaxed) {
            0 => 60,
            key => (key - 1).min(127) as u8,
        }
    }

    /// Audio thread: reports the key that was played last.
    pub(crate) fn report_key(&self, key: Option<u8>) {
        if let Some(key) = key {
            self.last_key.store(u32::from(key) + 1, Ordering::Relaxed);
        }
    }

    /// What just played, for displays.
    pub fn scope(&self) -> &Scope {
        &self.scope
    }

    /// The modulation matrix. Not for the audio thread.
    pub fn matrix(&self) -> &ModMatrix {
        &self.matrix
    }

    /// Quarter notes per minute, unless a DAW gives the tempo.
    pub fn tempo(&self) -> f32 {
        match f32::from_bits(self.tempo.load(Ordering::Relaxed)) {
            0.0 => Transport::default().tempo,
            tempo => tempo,
        }
    }

    /// Changes the tempo.
    pub fn set_tempo(&self, tempo: f32) {
        self.tempo.store(tempo.to_bits(), Ordering::Relaxed);
    }

    /// Interface: where modulation holds a knob in the newest note, if one sounds.
    pub fn modulated_position(&self, id: ParamId) -> Option<f32> {
        let bits = self.modulated.positions[id.index()].load(Ordering::Relaxed);
        Some(f32::from_bits(bits)).filter(|p| p.is_finite())
    }

    /// Interface: time in the shape of an LFO in the newest note, if one sounds.
    pub fn lfo_phase(&self, lfo: usize) -> Option<f32> {
        let bits = self.modulated.lfo_phases.get(lfo)?.load(Ordering::Relaxed);
        Some(f32::from_bits(bits)).filter(|p| p.is_finite())
    }

    /// Interface: what an LFO gives in the newest note, 0 to 1, if one sounds.
    pub fn lfo_value(&self, lfo: usize) -> Option<f32> {
        let bits = self.modulated.lfo_values.get(lfo)?.load(Ordering::Relaxed);
        Some(f32::from_bits(bits)).filter(|v| v.is_finite())
    }

    /// Audio thread: reports where modulation holds a knob.
    pub(crate) fn report_position(&self, id: ParamId, position: Option<f32>) {
        let bits = position.unwrap_or(f32::NAN).to_bits();
        self.modulated.positions[id.index()].store(bits, Ordering::Relaxed);
    }

    /// Interface: the step of the arpeggiator that sounds, if it plays.
    pub fn arp_step(&self) -> Option<usize> {
        (self.arp_step.load(Ordering::Relaxed) as usize).checked_sub(1)
    }

    /// Audio thread: reports the step of the arpeggiator.
    pub(crate) fn report_arp_step(&self, step: Option<usize>) {
        let step = step.map_or(0, |s| s as u32 + 1);
        self.arp_step.store(step, Ordering::Relaxed);
    }

    /// Audio thread: reports where the LFOs stand.
    pub(crate) fn report_lfos(&self, state: Option<&ModulationState>) {
        let none = [f32::NAN; LFO_COUNT];
        for (all, new) in [
            (&self.modulated.lfo_phases, state.map(|s| s.lfo_phases)),
            (&self.modulated.lfo_values, state.map(|s| s.lfo_values)),
        ] {
            for (to, value) in all.iter().zip(new.unwrap_or(none)) {
                to.store(value.to_bits(), Ordering::Relaxed);
            }
        }
    }

    /// What MIDI keyboards do.
    pub(crate) fn midi(&self) -> &MidiState {
        &self.midi
    }

    /// Interface: these keys are down now, and `pressed` went down since the last call.
    pub fn set_keys(&self, held: Keys, pressed: Keys) {
        // `tapped` first: if the audio thread looks in between, the note starts now and is
        // found held one block later. The other way round it would start twice.
        self.tapped.add(pressed);
        self.held.store(held);
    }

    /// Interface: the window has closed, so no key is down any more.
    pub fn release_keys(&self) {
        self.tapped.take();
        self.held.store(0);
    }

    /// Audio thread: keys that are down, and keys pressed since the last call.
    pub(crate) fn take_keys(&self) -> (Keys, Keys) {
        // `held` first: a key pressed between the two is then found as tapped and starts once.
        let held = self.held.load();
        (held, self.tapped.take())
    }

    /// Interface: the notes that are held now, wherever they come from: this keyboard, MIDI, a DAW
    /// or a pattern.
    pub fn sounding_keys(&self) -> Keys {
        self.sounding.load()
    }

    /// Audio thread: reports the notes that are held.
    pub(crate) fn report_notes(&self, notes: Keys) {
        self.sounding.store(notes);
    }

    /// Interface: starts the self-test, or stops it if it runs.
    pub fn click_self_test(&self) {
        self.self_test_clicked.fetch_xor(true, Ordering::AcqRel);
    }

    /// Audio thread: was the self-test button clicked since the last call?
    pub(crate) fn take_self_test_click(&self) -> bool {
        self.self_test_clicked.swap(false, Ordering::AcqRel)
    }

    /// Interface: is the self-test playing?
    pub fn self_test_is_running(&self) -> bool {
        self.self_test_running.load(Ordering::Relaxed)
    }

    /// Interface: the largest output level since the last call (1 = full scale).
    pub fn take_peak(&self) -> f32 {
        f32::from_bits(self.peak.swap(0, Ordering::Relaxed))
    }

    /// Interface: number of sounding notes.
    pub fn voices(&self) -> u32 {
        self.voices.load(Ordering::Relaxed)
    }

    /// Audio thread: reports what just played.
    pub(crate) fn report(&self, peak: f32, voices: usize, self_test_running: bool) {
        // Positive floats sort like their bits.
        self.peak.fetch_max(peak.abs().to_bits(), Ordering::Relaxed);
        self.voices.store(voices as u32, Ordering::Relaxed);
        self.self_test_running
            .store(self_test_running, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_of_the_whole_range_arrive() {
        let s = SharedState::default();
        let keys = 1 | 1 << 63 | 1 << 64 | 1 << 127;
        s.set_keys(keys, 1 << 100);
        assert_eq!(s.take_keys(), (keys, 1 << 100));
        assert_eq!(s.take_keys(), (keys, 0), "taps are reported once");
    }

    #[test]
    fn the_peak_is_the_largest_since_the_last_look() {
        let s = SharedState::default();
        s.report(0.5, 1, false);
        s.report(0.2, 1, false);
        assert_eq!(s.take_peak(), 0.5);
        assert_eq!(s.take_peak(), 0.0);
    }
}
