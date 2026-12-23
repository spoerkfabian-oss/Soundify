//! The synthesizer: notes in, stereo sound out.

use std::sync::Arc;

use crate::envelope::EnvelopeRates;
use crate::fm::Ramp;
use crate::halfband::Halfband;
use crate::noise::NoiseControl;
use crate::noise_library::noise_library;
use crate::noise_sample::NoiseSample;
use crate::oscillator::{OscillatorControl, Source, Waves};
use crate::patch::{Patch, OSCILLATOR_COUNT};
use crate::pitch::PitchControl;
use crate::self_test::{PhraseEvent, PhrasePlayer};
use crate::smoothing::{block_coefficient, Smoother};
use crate::tables::{OwnWavetables, Tables};
use crate::voice::{Voice, VoiceBlock};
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
    controls: [OscillatorControl; OSCILLATOR_COUNT],
    warped: [WarpedCycle; OSCILLATOR_COUNT],
    /// The oscillator that may compute a new warped cycle in this block.
    turn: usize,
    halfband: Halfband,
    sub: OscillatorControl,
    noise: NoiseControl,
    noises: Arc<[NoiseSample]>,
    pitch: PitchControl,
    /// Pitch bend from -1 to 1.
    bend: f32,
    /// Mod wheel from 0 to 1.
    wheel: f32,
    /// The sustain pedal is down.
    pedal: bool,
    master: Smoother,
    last_master: f32,
    notes_started: u64,
    random_state: u32,
    self_test: Option<PhrasePlayer>,
}

impl Engine {
    /// Creates a silent engine that plays `patch` with the built-in tables `library`.
    pub fn new(library: Arc<[Wavetable]>, sample_rate: f32, patch: Patch) -> Self {
        Self {
            tables: Tables::new(library),
            tables_settled: true,
            sample_rate,
            patch,
            voices: Default::default(),
            controls: Default::default(),
            warped: std::array::from_fn(|_| WarpedCycle::new()),
            turn: 0,
            halfband: Halfband::new(),
            sub: Default::default(),
            noise: Default::default(),
            noises: noise_library(),
            pitch: Default::default(),
            bend: 0.0,
            wheel: 0.0,
            pedal: false,
            master: Smoother::default(),
            last_master: 0.0,
            notes_started: 0,
            random_state: 0x9E37_79B9,
            self_test: None,
        }
    }

    /// Changes the sound. Playing notes follow without clicks.
    pub fn set_patch(&mut self, patch: Patch) {
        self.patch = patch;
    }

    /// Exchanges the own tables of all oscillators; playing notes follow without clicks.
    /// Returns false if notes still have to leave the tables before: then nothing happens,
    /// try again after the next samples. Tables may be let go here, so the caller must see to
    /// it that somebody outside the audio thread holds them too.
    pub fn set_own_tables(&mut self, own: &OwnWavetables) -> bool {
        if !self.tables_settled {
            return false;
        }
        self.tables_settled = !self.tables.set_own(own);
        true
    }

    /// Starts a note. `velocity` is 0 to 1. A note that still sounds is played again in its
    /// slot; with all slots busy the least audible one is taken over.
    pub fn note_on(&mut self, note: u8, velocity: f32) {
        self.notes_started += 1;
        let (sample_rate, age) = (self.sample_rate, self.notes_started);
        let slot = self
            .voices
            .iter_mut()
            .min_by_key(|v| (!v.plays(note), v.steal_order()));
        if let Some(voice) = slot {
            voice.press(note, velocity.clamp(0.0, 1.0), sample_rate, age);
        }
    }

    /// Releases a note; unknown notes are ignored. While the sustain pedal is down, the note
    /// goes on until the pedal comes up.
    pub fn note_off(&mut self, note: u8) {
        if self.pedal {
            let held = self.voices.iter_mut().filter(|v| v.holds(note));
            held.for_each(Voice::sustain);
        } else {
            self.release(note);
        }
    }

    /// Releases a note, whatever the pedal does.
    pub fn release(&mut self, note: u8) {
        let held = self.voices.iter_mut().filter(|v| v.holds(note));
        held.for_each(Voice::release);
    }

    /// The sustain pedal goes down or comes up.
    pub fn set_sustain(&mut self, down: bool) {
        self.pedal = down;
        if !down {
            let sustained = self.voices.iter_mut().filter(|v| v.is_sustained());
            sustained.for_each(Voice::release);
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
        self.wheel = if wheel.is_finite() {
            wheel.clamp(0.0, 1.0)
        } else {
            0.0
        };
    }

    /// Releases all notes and the sustain pedal, and stops the self-test.
    pub fn release_all(&mut self) {
        self.self_test = None;
        self.pedal = false;
        self.voices.iter_mut().for_each(Voice::release);
    }

    /// Silences everything at once and puts pedal, pitch bend and mod wheel at rest.
    pub fn reset(&mut self) {
        self.pedal = false;
        self.bend = 0.0;
        self.wheel = 0.0;
        self.self_test = None;
        self.voices = Default::default();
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
        let Some(mut player) = self.self_test else {
            return available;
        };
        player.play_current(|event| match event {
            PhraseEvent::Press(note, velocity) => self.note_on(note, velocity),
            PhraseEvent::Release(note) => self.release(note),
        });
        let len = player.until_next(available);
        player.advance(len);
        self.self_test = (!player.is_over()).then_some(player);
        len
    }

    /// Renders one control block into silent buffers.
    fn render_block(&mut self, left: &mut [f32], right: &mut [f32]) {
        soundify_profiling::zone!("Control block");
        let len = left.len().min(right.len()).min(CONTROL_BLOCK);
        // At the end of this block every sounding note plays the newest tables.
        self.tables_settled = true;
        // Nothing sounds: new settings can apply at once, without a glide.
        if self.voices.iter().all(|v| !v.is_active()) {
            // No warp has to be computed, and the next note starts with the settings of then.
            self.last_master = self.master.snap(self.patch.master_gain * HEADROOM);
            return;
        }
        let silent = self.voices.iter().all(|v| !v.is_active() || v.is_fresh());
        let coefficient = if silent {
            1.0
        } else {
            block_coefficient(len, self.sample_rate)
        };
        let settings = &self.patch.oscillators;
        let (tables, rate) = (&self.tables, self.sample_rate);
        // The oscillators take turns with new warped cycles, so that never both fall into the
        // same block.
        self.turn = 1 - self.turn.min(1);
        let turn = self.turn;
        let mut next = |i: usize| {
            soundify_profiling::zone!("Oscillator settings and warp");
            let s = &settings[i];
            let wave = tables.choose(i, s);
            let warped = self.warped[i].advance(tables, wave, s, len, rate, silent, i == turn);
            let source = Source::of(i, settings, tables);
            self.controls[i].next_block(&settings[i], source, warped, coefficient)
        };
        let pitch_factor = self.pitch.next_block(
            self.bend * self.patch.bend_range * 100.0,
            self.wheel,
            len,
            self.sample_rate,
            coefficient,
        );
        let block = VoiceBlock {
            oscillators: [next(0), next(1)],
            sub: self.sub.next_block(
                &self.patch.sub.as_oscillator(),
                Source::table(0),
                Ramp::default(),
                coefficient,
            ),
            noise: self.noise.next_block(
                &self.patch.noise,
                pitch_factor,
                self.sample_rate,
                coefficient,
            ),
            pitch_factor,
            envelope: EnvelopeRates::new(&self.patch.amp_envelope, self.sample_rate),
        };
        let target = self.patch.master_gain * HEADROOM;
        let master = if silent {
            self.last_master = target;
            self.master.snap(target)
        } else {
            self.master.advance(target, coefficient)
        };
        let mut gain = std::mem::replace(&mut self.last_master, master);
        let gain_step = (master - gain) / len.max(1) as f32;

        let mut mix = [[0.0; CONTROL_BLOCK]; 2];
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
            noises: &self.noises,
            halfband: &self.halfband,
        };
        soundify_profiling::zone!("Voices");
        for voice in &mut self.voices {
            voice.render(&block, &waves, &mut random, len, &mut mix);
        }
        let [mix_left, mix_right] = &mix;
        for (((l, r), ml), mr) in left.iter_mut().zip(right).zip(mix_left).zip(mix_right) {
            *l = ml * gain;
            *r = mr * gain;
            gain += gain_step;
        }
    }
}
