//! The synthesizer: notes in, stereo sound out.

use std::sync::Arc;

use crate::arpeggiator::{ArpSettings, Arpeggiator};
use crate::buses::{Buses, Surroundings, CHAINS};
use crate::controls::{ControlInput, Controls};
use crate::halfband::Halfband;
use crate::modulation::{
    BlockTime, FreeLfos, Hands, Modulation, ModulationState, NoteInput, NoteModulation, Part,
    Transport,
};
use crate::oscillator::{StereoBlock, Waves};
use crate::patch::{Patch, OSCILLATOR_COUNT};
use crate::pitch::PitchControl;
use crate::room::Room;
use crate::self_test::{PhraseEvent, PhrasePlayer};
use crate::sequencer::{Clip, ClipSettings, Sequencer};
use crate::smoothing::{block_coefficient, Smoother};
use crate::tables::{OwnSamples, OwnSounds, OwnWavetables, Tables};
use crate::voice::Voice;
use crate::voicing::{Glide, HeldKeys};
use crate::warp::WarpedCycle;
use crate::wavetable::Wavetable;
use crate::CONTROL_BLOCK;

/// Most notes that sound at the same time.
pub const MAX_VOICES: usize = 16;

/// Level of a single full note, so that chords stay below full scale.
const HEADROOM: f32 = 0.35;

/// The sound engine. Creating it allocates; everything else is real-time safe.
#[derive(Debug, Clone)]
pub struct Engine {
    tables: Tables,
    /// Every note has switched to the newest own tables, so older ones are out of use.
    tables_settled: bool,
    sample_rate: f32,
    patch: Patch,
    voices: [Voice; MAX_VOICES],
    controls: Controls,
    modulation: Modulation,
    free_lfos: FreeLfos,
    tempo: f32,
    /// Where the modulation of the newest note stands.
    modulation_state: Option<ModulationState>,
    /// The modulation of the newest note. It moves the effects on while they fade away.
    last_note: Option<(NoteModulation, NoteInput)>,
    effects: Buses,
    warped: [WarpedCycle; OSCILLATOR_COUNT],
    /// The oscillator that may compute a new warped cycle in this block.
    turn: usize,
    halfband: Halfband,
    pitch: PitchControl,
    /// Pitch bend from -1 to 1.
    bend: f32,
    /// Mod wheel and aftertouch.
    hands: Hands,
    /// The sustain pedal is down.
    pedal: bool,
    master: Smoother,
    last_master: f32,
    notes_started: u64,
    random_state: u32,
    self_test: Option<PhrasePlayer>,
    arpeggiator: Arpeggiator,
    sequencer: Sequencer,
    /// Keys that are down, apart from those that start a pattern, as bits.
    fingers: u128,
    /// Notes that the sequencer holds. Both can hold the same one.
    clip_notes: u128,
    last_key: Option<u8>,
    /// Only used while one note sounds at a time.
    held: HeldKeys,
    /// How many of the voices may be used.
    voice_limit: usize,
    wheel_vibrato: bool,
}

impl Engine {
    /// Creates a silent engine that plays `patch` with the built-in tables `library`.
    pub fn new(library: Arc<[Wavetable]>, sample_rate: f32, patch: Patch) -> Self {
        Self {
            tables: Tables::new(library),
            tables_settled: true,
            sample_rate,
            patch,
            voices: std::array::from_fn(|_| Voice::new(sample_rate)),
            controls: Default::default(),
            modulation: Default::default(),
            free_lfos: Default::default(),
            tempo: Transport::default().tempo,
            modulation_state: None,
            last_note: None,
            effects: Buses::new(sample_rate),
            warped: std::array::from_fn(|_| WarpedCycle::new()),
            turn: 0,
            halfband: Halfband::new(),
            pitch: Default::default(),
            bend: 0.0,
            hands: Hands::default(),
            pedal: false,
            master: Smoother::default(),
            last_master: 0.0,
            notes_started: 0,
            random_state: 0x9E37_79B9,
            self_test: None,
            arpeggiator: Default::default(),
            sequencer: Default::default(),
            fingers: 0,
            clip_notes: 0,
            last_key: None,
            held: Default::default(),
            voice_limit: MAX_VOICES,
            wheel_vibrato: true,
        }
    }

    /// Changes the sound. Playing notes follow without clicks.
    pub fn set_patch(&mut self, patch: Patch) {
        if self.patch.voicing.mono && !patch.voicing.mono {
            // The note that sounds goes on like any other.
            if self.held.newest_is_sustained() {
                let held = self.voices.iter_mut().filter(|v| v.is_held());
                held.for_each(Voice::sustain);
            }
            self.held.clear();
        }
        self.patch = patch;
    }

    /// Changes how many notes sound at most, 1 to [`MAX_VOICES`]. If more are held, those fade
    /// out whose loss is heard least.
    pub fn set_voice_limit(&mut self, count: usize) {
        self.voice_limit = count.clamp(1, MAX_VOICES);
        while self.held_voices() > self.voice_limit {
            let held = self.voices.iter_mut().filter(|v| v.is_held());
            match held.min_by_key(|v| v.steal_order()) {
                Some(voice) => voice.release(),
                None => return,
            }
        }
    }

    fn held_voices(&self) -> usize {
        self.voices.iter().filter(|v| v.is_held()).count()
    }

    /// Whether the mod wheel makes a vibrato, apart from what it is assigned to.
    pub fn set_wheel_vibrato(&mut self, on: bool) {
        self.wheel_vibrato = on;
    }

    /// Changes the envelopes, LFOs and assignments. Playing notes follow without clicks.
    pub fn set_modulation(&mut self, modulation: Modulation) {
        self.modulation = modulation;
    }

    /// Changes the arpeggiator. Switched on or off, it takes over the keys that are down or
    /// gives them back.
    pub fn set_arpeggiator(&mut self, settings: ArpSettings) {
        let before = self.arpeggiator.clone();
        if !self.arpeggiator.set(settings) {
            return;
        }
        if settings.enabled {
            // Everything, not only what the arpeggiator knows: from now on no key reaches the
            // voices, so nothing else would end them.
            self.held.clear();
            self.voices.iter_mut().for_each(Voice::release);
        } else {
            before.sounding().for_each(|n| self.release(n));
            let keys = self.arpeggiator.clone();
            keys.key_notes().for_each(|(n, v)| self.start_note(n, v));
        }
    }

    /// The step of the arpeggiator that sounds, if it plays.
    pub fn arpeggiator_step(&self) -> Option<usize> {
        self.arpeggiator.current_step()
    }

    /// Changes the sequencer. If keys go another way from now on, everything that sounds is
    /// released.
    pub fn set_sequencer(&mut self, settings: ClipSettings) {
        if self.sequencer.set(settings) {
            self.let_everything_go();
        }
    }

    /// Chooses the pattern of the sequencer. Somebody outside the audio thread must hold it
    /// too, as long as the engine may.
    pub fn set_clip(&mut self, clip: &Option<Arc<Clip>>) {
        if self.sequencer.set_clip(clip) {
            self.let_everything_go();
        }
    }

    /// The key that was pressed last.
    pub fn last_key(&self) -> Option<u8> {
        self.last_key
    }

    /// Place in the pattern of the sequencer in quarter notes, while it runs.
    pub fn sequencer_place(&self) -> Option<f32> {
        self.sequencer.place()
    }

    fn let_everything_go(&mut self) {
        (self.fingers, self.clip_notes) = (0, 0);
        self.pedal = false;
        self.arpeggiator.clear();
        self.held.clear();
        self.voices.iter_mut().for_each(Voice::release);
    }

    /// Tells the tempo and the place in the song, for everything that follows them. Nonsense is
    /// ignored.
    pub fn set_transport(&mut self, transport: Transport) {
        if transport.tempo.is_finite() {
            self.tempo = transport.tempo.clamp(1.0, 1_000.0);
        }
        self.arpeggiator.follow(transport.beat);
        self.sequencer.follow(transport.beat);
        if let Some(beat) = transport.beat {
            self.free_lfos.follow_song(&self.modulation, beat);
        }
    }

    /// Where the modulation of the newest note stands, if one is modulated.
    pub fn modulation_state(&self) -> Option<&ModulationState> {
        self.modulation_state.as_ref()
    }

    /// Exchanges the own tables of all oscillators; playing notes follow without clicks.
    /// Returns false if notes still have to leave the tables before: then nothing happens,
    /// try again after the next samples. Tables may be let go here, so the caller must see to
    /// it that somebody outside the audio thread holds them too.
    pub fn set_own_tables(&mut self, own: &OwnWavetables) -> bool {
        self.set_own_sounds(OwnSounds {
            tables: Some(own),
            ..OwnSounds::default()
        })
    }

    /// The same for the recordings of all oscillators.
    pub fn set_own_samples(&mut self, own: &OwnSamples) -> bool {
        self.set_own_sounds(OwnSounds {
            samples: Some(own),
            ..OwnSounds::default()
        })
    }

    /// Exchanges all at once, as far as given. The rules are those of
    /// [`Engine::set_own_tables`].
    pub fn set_own_sounds(&mut self, own: OwnSounds) -> bool {
        if !self.tables_settled {
            return false;
        }
        let tables = own.tables.is_some_and(|t| self.tables.set_own(t));
        let samples = own.samples.is_some_and(|s| self.tables.set_samples(s));
        let instruments = own.instruments;
        let instruments = instruments.is_some_and(|i| self.tables.set_instruments(i));
        self.tables_settled = !tables && !samples && !instruments;
        true
    }

    /// Chooses the room of the convolver, which changes when it has faded out. Somebody outside
    /// the audio thread must hold it too, as long as the engine may.
    pub fn set_room(&mut self, room: &Option<Arc<Room>>) {
        self.effects.set_room(room);
    }

    /// Presses a key. `velocity` is 0 to 1. The sequencer gets the key if keys start its
    /// pattern, else the arpeggiator if it is on, else the voices. Nonsense is silence.
    pub fn note_on(&mut self, note: u8, velocity: f32) {
        // `clamp` lets through what is not a number, and the output would be none either.
        let velocity = if velocity.is_finite() {
            velocity.clamp(0.0, 1.0)
        } else {
            0.0
        };
        self.last_key = Some(note.min(127));
        if self.sequencer.takes_keys() {
            self.sequencer.press(note, velocity);
        } else {
            self.fingers |= 1 << note.min(127);
            self.key_down(note, velocity);
        }
    }

    /// A key, or a note of the sequencer.
    fn key_down(&mut self, note: u8, velocity: f32) {
        self.arpeggiator.press(note.min(127), velocity);
        if !self.arpeggiator.is_on() {
            self.start_note(note, velocity);
        }
    }

    /// Starts a note. A note that still sounds is played again in its
    /// slot; with all slots busy the least audible one is taken over.
    fn start_note(&mut self, note: u8, velocity: f32) {
        let (note, velocity) = (note.min(127), velocity.clamp(0.0, 1.0));
        if self.patch.voicing.mono {
            self.held.press(note, velocity);
            self.play_alone(note, velocity);
            return;
        }
        let glide = self.glide_to(note);
        let held_only = self.held_voices() >= self.voice_limit;
        let sounding_only = self.active_voices() >= self.voice_limit;
        let slot = self
            .voices
            .iter_mut()
            .filter(|v| v.is_held() || !held_only && (v.is_active() || !sounding_only))
            .min_by_key(|v| (!v.plays(note), v.steal_order()));
        self.notes_started += 1;
        if let Some(voice) = slot {
            voice.press(note, velocity, glide, self.sample_rate, self.notes_started);
        }
    }

    /// Plays the only note, in the slot of the one before if that still sounds.
    fn play_alone(&mut self, note: u8, velocity: f32) {
        let glide = self.glide_to(note);
        let slots = self.voices.iter().enumerate();
        // Without one that sounds, any does.
        let newest = slots.max_by_key(|(_, v)| (v.is_active(), v.age()));
        let Some(newest) = newest.map(|(i, _)| i) else {
            return;
        };
        self.notes_started += 1;
        for (i, voice) in self.voices.iter_mut().enumerate() {
            if i != newest {
                // From before there was only one.
                voice.release();
            } else if self.patch.voicing.legato && voice.is_held() {
                voice.move_to(note, glide, self.sample_rate, self.notes_started);
            } else {
                voice.press(note, velocity, glide, self.sample_rate, self.notes_started);
            }
        }
    }

    /// The way from the last note to this one.
    fn glide_to(&self, note: u8) -> Glide {
        let settings = &self.patch.voicing;
        let last = self.voices.iter().max_by_key(|v| v.age());
        // Slots that never played have the age 0.
        let last = last.filter(|v| v.age() > 0);
        let Some(last) = last.filter(|_| settings.glide_always || self.is_any_held()) else {
            return Glide::default();
        };
        // Keys pressed together are a chord: they come from the same note.
        if last.is_just_pressed() && !last.glides() {
            return Glide::default();
        }
        let from = last.semitone() - f32::from(note);
        Glide::new(from, settings.glide_seconds, self.sample_rate)
    }

    fn is_any_held(&self) -> bool {
        self.voices.iter().any(Voice::is_held)
    }

    /// Releases a note; unknown notes are ignored. While the sustain pedal is down, the note
    /// goes on until the pedal comes up.
    pub fn note_off(&mut self, note: u8) {
        if self.sequencer.takes_keys() {
            self.sequencer.lift(note);
        } else if self.finger_goes(note) {
            self.key_up(note);
        }
    }

    /// A finger leaves a key. False if the sequencer still holds the note.
    fn finger_goes(&mut self, note: u8) -> bool {
        let bit = 1 << note.min(127);
        self.fingers &= !bit;
        self.clip_notes & bit == 0
    }

    fn key_up(&mut self, note: u8) {
        self.arpeggiator.lift(note);
        if self.arpeggiator.is_on() {
            return;
        }
        if self.pedal && self.held.contains(note) {
            self.held.sustain(note);
        } else if self.pedal {
            let held = self.voices.iter_mut().filter(|v| v.holds(note));
            held.for_each(Voice::sustain);
        } else {
            self.release(note);
        }
    }

    /// Releases a key, whatever the pedal does.
    pub fn cut_off(&mut self, note: u8) {
        if self.sequencer.takes_keys() {
            self.sequencer.lift(note);
            return;
        }
        if !self.finger_goes(note) {
            return;
        }
        self.arpeggiator.cut_off(note);
        if !self.arpeggiator.is_on() {
            self.release(note);
        }
    }

    fn release(&mut self, note: u8) {
        if self.held.contains(note) {
            self.change_held(|held| held.lift(note));
            return;
        }
        let held = self.voices.iter_mut().filter(|v| v.holds(note));
        held.for_each(Voice::release);
    }

    /// Lets go of keys while only one note sounds. It goes back to the newest one that is left.
    fn change_held(&mut self, change: impl FnOnce(&mut HeldKeys)) {
        let before = self.held.newest();
        change(&mut self.held);
        match self.held.newest() {
            now if now == before => {}
            Some((note, velocity)) => self.play_alone(note, velocity),
            None => self.voices.iter_mut().for_each(Voice::release),
        }
    }

    /// The sustain pedal goes down or comes up.
    pub fn set_sustain(&mut self, down: bool) {
        if self.sequencer.takes_keys() {
            // It keeps the pattern going instead of its notes.
            self.sequencer.set_pedal(down);
            return;
        }
        self.pedal = down;
        self.arpeggiator.set_pedal(down);
        if !down {
            let sustained = self.voices.iter_mut().filter(|v| v.is_sustained());
            sustained.for_each(Voice::release);
            self.change_held(HeldKeys::pedal_up);
        }
    }

    /// Bends all notes, from -1 (down) to 1 (up). `Patch::bend_range` says how far.
    /// Nonsense is the centre.
    pub fn set_pitch_bend(&mut self, bend: f32) {
        self.bend = if bend.is_finite() {
            bend.clamp(-1.0, 1.0)
        } else {
            0.0
        };
    }

    /// Moves the mod wheel, 0 to 1. It makes a vibrato. Nonsense is
    /// its rest position.
    pub fn set_mod_wheel(&mut self, wheel: f32) {
        self.hands.wheel = if wheel.is_finite() {
            wheel.clamp(0.0, 1.0)
        } else {
            0.0
        };
    }

    /// Sets the aftertouch, 0 to 1. Nonsense is none.
    pub fn set_pressure(&mut self, pressure: f32) {
        self.hands.pressure = if pressure.is_finite() {
            pressure.clamp(0.0, 1.0)
        } else {
            0.0
        };
    }

    /// Releases all notes and the sustain pedal, and stops the self-test.
    pub fn release_all(&mut self) {
        self.self_test = None;
        self.sequencer.clear();
        self.let_everything_go();
    }

    /// Silences everything at once and puts pedal, pitch bend, mod wheel and
    /// aftertouch at rest.
    pub fn reset(&mut self) {
        self.pedal = false;
        self.bend = 0.0;
        self.hands = Hands::default();
        self.self_test = None;
        self.sequencer.clear();
        (self.fingers, self.clip_notes) = (0, 0);
        self.arpeggiator.clear();
        self.held.clear();
        self.voices.iter_mut().for_each(Voice::silence);
        self.last_note = None;
        self.effects.clear();
    }

    /// Plays the self-test phrase from the start.
    pub fn start_self_test(&mut self) {
        self.stop_self_test();
        self.self_test = Some(PhrasePlayer::new(self.sample_rate));
    }

    /// Stops the self-test phrase; its notes fade out.
    pub fn stop_self_test(&mut self) {
        if self.self_test.take().is_some() {
            PhrasePlayer::notes().for_each(|note| self.release(note));
        }
    }

    /// True until the last key of the self-test phrase was released.
    pub fn self_test_is_running(&self) -> bool {
        self.self_test.is_some()
    }

    /// Number of notes that sound right now, including fading ones.
    pub fn active_voices(&self) -> usize {
        self.voices.iter().filter(|v| v.is_active()).count()
    }

    /// The notes that are held now, also by the pedal or a pattern, as bits.
    pub fn held_notes(&self) -> u128 {
        let held = self.voices.iter().filter(|v| v.is_held());
        held.fold(0, |notes, voice| notes | voice.note_bit())
    }

    /// Renders the next samples, overwriting both buffers. If they differ in length, the
    /// rest of the longer one is silent.
    pub fn process(&mut self, left: &mut [f32], right: &mut [f32]) {
        left.fill(0.0);
        right.fill(0.0);
        let (mut left, mut right) = (left, right);
        loop {
            let available = left.len().min(right.len()).min(CONTROL_BLOCK);
            if available == 0 {
                return;
            }
            let len = self.play_self_test(available);
            let len = self.play_sequencer(len);
            let len = self.play_arpeggiator(len);
            self.sequencer.advance(len);
            if let Some(player) = &mut self.self_test {
                player.advance(len);
                self.self_test = (!player.is_over()).then_some(*player);
            }
            let (l, rest_left) = std::mem::take(&mut left).split_at_mut(len);
            let (r, rest_right) = std::mem::take(&mut right).split_at_mut(len);
            self.render_block(l, r);
            left = rest_left;
            right = rest_right;
        }
    }

    /// Plays due notes of the self-test. Returns how many samples (at most `available`) to
    /// render before the next one.
    fn play_self_test(&mut self, available: usize) -> usize {
        let Some(player) = self.self_test else {
            return available;
        };
        player.play_current(|event| match event {
            PhraseEvent::Press(note, velocity) => self.start_note(note, velocity),
            PhraseEvent::Release(note) => self.release(note),
        });
        let len = player.until_next(available);
        self.self_test = Some(player);
        len
    }

    /// Plays due notes of the sequencer. Returns how many samples (at most `available`) to
    /// render before the next one.
    fn play_sequencer(&mut self, available: usize) -> usize {
        let mut sequencer = std::mem::take(&mut self.sequencer);
        let ran = sequencer.is_running();
        let len = sequencer.play(
            available,
            self.tempo,
            self.sample_rate,
            |event| match event {
                PhraseEvent::Press(note, velocity) => {
                    self.clip_notes |= 1 << note.min(127);
                    self.key_down(note, velocity);
                }
                PhraseEvent::Release(note) => {
                    let bit = 1 << note.min(127);
                    self.clip_notes &= !bit;
                    if self.fingers & bit == 0 {
                        self.key_up(note);
                    }
                }
            },
        );
        if ran && !sequencer.is_running() {
            // Its last notes must not go on because of "hold".
            self.arpeggiator.let_released_go();
        }
        self.sequencer = sequencer;
        len
    }

    /// Plays due notes of the arpeggiator. Returns how many samples (at most `available`) to
    /// render before the next one.
    fn play_arpeggiator(&mut self, available: usize) -> usize {
        if !self.arpeggiator.is_on() {
            return available;
        }
        let mut arpeggiator = std::mem::take(&mut self.arpeggiator);
        let len = arpeggiator.play(
            available,
            self.tempo,
            self.sample_rate,
            |event| match event {
                PhraseEvent::Press(note, velocity) => self.start_note(note, velocity),
                PhraseEvent::Release(note) => self.release(note),
            },
        );
        self.arpeggiator = arpeggiator;
        len
    }

    /// Renders one control block into silent buffers.
    fn render_block(&mut self, left: &mut [f32], right: &mut [f32]) {
        soundify_profiling::zone!("Control block");
        let len = left.len().min(right.len()).min(CONTROL_BLOCK);
        // At the end of this block every sounding note plays the newest tables.
        self.tables_settled = true;
        let time = BlockTime {
            len,
            sample_rate: self.sample_rate,
            tempo: self.tempo,
        };
        if self.voices.iter().all(|v| !v.is_active()) {
            // No warp has to be computed, and the next note starts with the settings of then.
            self.modulation_state = None;
            if self.effects.rings() {
                let patch = self.resting_patch(&time);
                let silence = [[[0.0; CONTROL_BLOCK]; 2]; CHAINS];
                self.finish(&patch, silence, left, right);
            } else {
                // New settings can apply at once, without a glide.
                self.last_master = self.master.snap(self.patch.master_gain);
                self.effects.rest();
            }
            self.free_lfos.advance(&self.modulation, &time);
            return;
        }
        let silent = self.voices.iter().all(|v| !v.is_active() || v.is_fresh());
        let coefficient = if silent {
            1.0
        } else {
            block_coefficient(len, self.sample_rate)
        };
        // Every note gets its own settings if it is modulated.
        let (modulation, free, hands) = (&self.modulation, &self.free_lfos, self.hands);
        let mut patches: [Option<Patch>; MAX_VOICES] = [None; MAX_VOICES];
        let mut lead = (0, self.patch);
        self.modulation_state = None;
        for (voice, slot) in self.voices.iter_mut().zip(&mut patches) {
            if !voice.is_active() {
                continue;
            }
            let mut patch = self.patch;
            let state = voice.modulate(modulation, free, hands, &time, &mut patch);
            *slot = state.is_some().then_some(patch);
            if voice.age() >= lead.0 {
                lead = (voice.age(), patch);
                self.last_note = Some(voice.modulation(hands));
                self.modulation_state = state;
            }
        }
        self.free_lfos.advance(&self.modulation, &time);
        // What all notes share can only follow one of them: the newest.
        let (_, lead) = lead;

        let settings = &lead.oscillators;
        let (tables, rate) = (&self.tables, self.sample_rate);
        // The oscillators take turns with new warped cycles, so that never two fall into the
        // same block.
        self.turn = (self.turn + 1) % OSCILLATOR_COUNT;
        let turn = self.turn;
        let warped: &mut [WarpedCycle; OSCILLATOR_COUNT] = &mut self.warped;
        let warped = std::array::from_fn(|i| {
            soundify_profiling::zone!("Warp");
            let s = &settings[i];
            let wave = tables.choose(i, s);
            warped[i].advance(tables, wave, s, len, rate, silent, i == turn)
        });
        let input = ControlInput {
            tables,
            sample_rate: rate,
            coefficient,
            warped,
            pitch_factor: self.pitch.next_block(
                self.bend * self.patch.bend_range * 100.0,
                if self.wheel_vibrato {
                    self.hands.wheel
                } else {
                    0.0
                },
                len,
                rate,
                coefficient,
            ),
        };
        let before = self.controls;
        let block = self.controls.next_block(&self.patch, &input);
        // What goes into every effect chain.
        let mut mix = [[[0.0; CONTROL_BLOCK]; 2]; CHAINS];
        let state = &mut self.random_state;
        let mut random = || {
            // xorshift32
            *state ^= *state << 13;
            *state ^= *state >> 17;
            *state ^= *state << 5;
            *state
        };
        let waves = Waves {
            tables: &self.tables,
            warped: &self.warped,
            halfband: &self.halfband,
            sample_rate: self.sample_rate,
        };
        soundify_profiling::zone!("Voices");
        for (voice, patch) in self.voices.iter_mut().zip(&patches) {
            let own;
            let block = match patch {
                Some(patch) => {
                    own = voice.own_block(&block, &before, &self.modulation, patch, &input);
                    &own
                }
                None => &block,
            };
            voice.render(block, &waves, &mut random, len, &mut mix);
        }
        let samples = mix.iter_mut().flatten().flatten();
        samples.for_each(|s| *s *= HEADROOM);
        if silent && !self.effects.rings() {
            self.last_master = self.master.snap(lead.master_gain);
        }
        self.finish(&lead, mix, left, right);
    }

    /// The settings while only the effects still sound: the modulation of the last note
    /// goes on, or its effects would change when it ends.
    fn resting_patch(&mut self, time: &BlockTime) -> Patch {
        let mut patch = self.patch;
        let Some((note, input)) = &mut self.last_note else {
            return patch;
        };
        let moves = |part| self.modulation.moves(part);
        if moves(Part::Effects) || moves(Part::Master) {
            input.amp = 0.0;
            input.hands = self.hands;
            note.advance(&self.modulation, &self.free_lfos, input, time, &mut patch);
        }
        patch
    }

    /// Sends the notes of a block through the effects and the output volume.
    fn finish(
        &mut self,
        patch: &Patch,
        chains: [StereoBlock; CHAINS],
        left: &mut [f32],
        right: &mut [f32],
    ) {
        soundify_profiling::zone!("Effects");
        let len = left.len().min(right.len()).min(CONTROL_BLOCK);
        let coefficient = block_coefficient(len, self.sample_rate);
        let mix = self.effects.process(
            &patch.effects,
            &patch.side_chains,
            &patch.split,
            chains,
            &Surroundings {
                len,
                sample_rate: self.sample_rate,
                tempo: self.tempo,
                coefficient,
            },
        );
        let master = self.master.advance(patch.master_gain, coefficient);
        let mut gain = std::mem::replace(&mut self.last_master, master);
        let step = (master - gain) / len.max(1) as f32;
        let [mix_left, mix_right] = &mix;
        for (((l, r), ml), mr) in left.iter_mut().zip(right).zip(mix_left).zip(mix_right) {
            *l = ml * gain;
            *r = mr * gain;
            gain += step;
        }
    }
}
