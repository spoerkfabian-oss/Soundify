//! One playing note.

use crate::buses::CHAINS;
use crate::controls::{ControlInput, Controls, OwnControls};
use crate::envelope::{Envelope, EnvelopeRates};
use crate::filter::{pass_on, route, send, Filter, FilterBlock, Way};
use crate::modulation::{
    BlockTime, FreeLfos, Hands, Modulation, ModulationState, NoteInput, NoteModulation,
};
use crate::noise::{Noise, NoiseBlock};
use crate::oscillator::{Oscillator, OscillatorBlock, StereoBlock, Waves};
use crate::patch::{
    Patch, FILTER_COUNT, FILTER_SOURCES, MODULATORS, NOISE_PLACE, OSCILLATOR_COUNT,
    OSCILLATOR_PLACES, OUTPUTS, SUB_PLACE,
};
use crate::spectral::Spectral;
use crate::voicing::Glide;
use crate::CONTROL_BLOCK;

/// What all notes share during one control block.
#[derive(Debug, Clone, Copy)]
pub struct VoiceBlock {
    /// Oscillators A, B and C.
    pub oscillators: [OscillatorBlock; OSCILLATOR_COUNT],
    /// Sub oscillator.
    pub sub: OscillatorBlock,
    /// Noise source.
    pub noise: NoiseBlock,
    /// Filters.
    pub filters: [FilterBlock; FILTER_COUNT],
    /// The effect chains that sources and filters go to.
    pub ways: [Way; OUTPUTS],
    /// Factor for the pitch of all notes: pitch bend and vibrato.
    pub pitch_factor: f32,
    /// Rates of the volume envelope.
    pub envelope: EnvelopeRates,
}

/// A slot that plays one note at a time.
#[derive(Debug, Clone, Default)]
pub struct Voice {
    note: u8,
    velocity: f32,
    /// Pitch in cycles per sample, at the end of the glide.
    pitch: f32,
    glide: Glide,
    /// Notes started before this one.
    age: u64,
    /// The key is up and only the pedal holds the note.
    sustained: bool,
    /// The oscillators still have to be set up for a start from silence.
    fresh: bool,
    /// The last key press has not been rendered yet.
    just_pressed: bool,
    envelope: Envelope,
    oscillators: [Oscillator; OSCILLATOR_COUNT],
    /// For oscillators that play the tones of a recording: large, so not inside of them.
    spectral: Vec<Spectral>,
    sub: Oscillator,
    noise: Noise,
    filters: [Filter; FILTER_COUNT],
    modulation: NoteModulation,
    controls: OwnControls,
}

impl Voice {
    /// A silent slot. Allocates.
    pub fn new(sample_rate: f32) -> Self {
        Self {
            filters: std::array::from_fn(|_| Filter::new(sample_rate)),
            spectral: vec![Spectral::default(); OSCILLATOR_COUNT],
            ..Self::default()
        }
    }

    /// Ends the note at once.
    pub fn silence(&mut self) {
        let mut filters = std::mem::take(&mut self.filters);
        filters.iter_mut().for_each(Filter::clear);
        // Every note sets it up when it starts.
        let spectral = std::mem::take(&mut self.spectral);
        *self = Self {
            filters,
            spectral,
            ..Self::default()
        };
    }

    /// Starts a note. If the slot still sounds, the new note takes over its phases and
    /// levels, which avoids a click.
    pub fn press(&mut self, note: u8, velocity: f32, glide: Glide, sample_rate: f32, age: u64) {
        // A second press before the first was rendered must not cancel the fresh start.
        if !self.envelope.is_active() {
            self.fresh = true;
            // The other envelopes stood still in silence.
            self.modulation = NoteModulation::default();
        }
        self.oscillators
            .iter_mut()
            .for_each(|o| o.press_again(age as u32));
        self.velocity = velocity;
        self.move_to(note, glide, sample_rate, age);
        self.envelope.press();
        self.modulation.press(age as u32);
    }

    /// A key takes over the note, which goes on sounding with another pitch.
    pub fn move_to(&mut self, note: u8, glide: Glide, sample_rate: f32, age: u64) {
        self.sustained = false;
        self.just_pressed = true;
        self.age = age;
        self.note = note;
        self.pitch = 440.0 * ((f32::from(note) - 69.0) / 12.0).exp2() / sample_rate;
        self.glide = glide;
    }

    /// True for a key press that has not been rendered yet.
    pub fn is_just_pressed(&self) -> bool {
        self.just_pressed
    }

    /// True while the pitch is on its way.
    pub fn glides(&self) -> bool {
        self.glide.offset() != 0.0
    }

    /// The note it plays, in semitones, with a glide that is under way.
    pub fn semitone(&self) -> f32 {
        // The glide of a note that has ended stands still somewhere on its way.
        let glide = if self.is_active() {
            self.glide.offset()
        } else {
            0.0
        };
        f32::from(self.note) + glide
    }

    /// The key goes up while the pedal is down: the note stays until the pedal comes up.
    pub fn sustain(&mut self) {
        self.sustained = true;
    }

    /// True while only the pedal holds the note.
    pub fn is_sustained(&self) -> bool {
        self.sustained
    }

    /// Lets the note fade out.
    pub fn release(&mut self) {
        self.sustained = false;
        self.envelope.release();
        self.modulation.release();
    }

    /// True until the note has faded out.
    pub fn is_active(&self) -> bool {
        self.envelope.is_active()
    }

    /// True for a note that starts from silence and has not been rendered yet.
    pub fn is_fresh(&self) -> bool {
        self.fresh
    }

    /// True while a key or the pedal holds the slot.
    pub fn is_held(&self) -> bool {
        self.is_active() && !self.envelope.is_releasing()
    }

    /// True while the slot plays `note` with its key or the pedal held.
    pub fn holds(&self, note: u8) -> bool {
        self.plays(note) && !self.envelope.is_releasing()
    }

    /// True while the slot plays `note`, held or fading out.
    pub fn plays(&self, note: u8) -> bool {
        self.is_active() && self.note == note
    }

    /// Its note, as a bit.
    pub fn note_bit(&self) -> u128 {
        1 << self.note.min(127)
    }

    /// Notes started before this one.
    pub fn age(&self) -> u64 {
        self.age
    }

    /// Changes `patch` to what the modulation makes of it at the start of a block. Returns
    /// where the modulation stands, or nothing if this note is not modulated.
    pub fn modulate(
        &mut self,
        modulation: &Modulation,
        free: &FreeLfos,
        hands: Hands,
        time: &BlockTime,
        patch: &mut Patch,
    ) -> Option<ModulationState> {
        if self.fresh {
            self.controls = OwnControls::default();
        }
        if !modulation.is_used() && !self.controls.is_used() {
            return None;
        }
        let input = self.note_input(hands);
        Some(
            self.modulation
                .advance(modulation, free, &input, time, patch),
        )
    }

    fn note_input(&self, hands: Hands) -> NoteInput {
        NoteInput {
            amp: self.envelope.level(),
            velocity: self.velocity,
            note: self.note,
            hands,
        }
    }

    /// The envelopes and LFOs of this note, to go on with them after its end.
    pub fn modulation(&self, hands: Hands) -> (NoteModulation, NoteInput) {
        (self.modulation, self.note_input(hands))
    }

    /// What this note does during a block if it is modulated. `before` are the controls of
    /// all notes at the start of the block.
    pub fn own_block(
        &mut self,
        shared: &VoiceBlock,
        before: &Controls,
        modulation: &Modulation,
        patch: &Patch,
        input: &ControlInput,
    ) -> VoiceBlock {
        let mut input = *input;
        if self.fresh {
            input.coefficient = 1.0;
        }
        self.controls.take(before, |part| modulation.moves(part));
        self.controls.next_block(shared, patch, &input)
    }

    /// Sorts slots by how little their loss is heard: silent, fading out (quietest first),
    /// held by the pedal, held by a key (oldest first).
    pub fn steal_order(&self) -> (u8, u32, u64) {
        if !self.is_active() {
            (0, 0, 0)
        } else if self.envelope.is_releasing() {
            // Bits of positive floats sort like the floats.
            (1, self.envelope.level().max(0.0).to_bits(), self.age)
        } else {
            (if self.sustained { 2 } else { 3 }, 0, self.age)
        }
    }

    /// Adds `len` samples (at most a control block) to `out`.
    pub fn render(
        &mut self,
        block: &VoiceBlock,
        waves: &Waves,
        random: &mut impl FnMut() -> u32,
        len: usize,
        out: &mut [StereoBlock; CHAINS],
    ) {
        if !self.is_active() {
            return;
        }
        let glide = self.glide.offset();
        let pitch = self.pitch * block.pitch_factor * (glide / 12.0).exp2();
        self.oscillators.iter_mut().for_each(|o| o.set_glide(glide));
        self.glide.advance(len);
        let silence: StereoBlock = [[0.0; CONTROL_BLOCK]; 2];
        // What goes into every effect chain, and into every filter.
        let mut raw = [silence; CHAINS];
        let mut wet = [silence; FILTER_COUNT];
        let ways = &block.ways;
        if self.fresh {
            self.filters.iter_mut().for_each(Filter::clear);
        }
        let velocity = self.velocity;
        for (i, oscillator) in self.oscillators.iter_mut().enumerate() {
            let own = &block.oscillators[i];
            let other = &block.oscillators[MODULATORS[i]];
            if self.fresh && i < 2 {
                oscillator.start(own, pitch, velocity, &mut *random, self.spectral.get_mut(i));
            } else if self.fresh {
                // Came later: with numbers of its own it leaves A and B as they were.
                oscillator.start(
                    own,
                    pitch,
                    velocity,
                    numbers(self.age),
                    self.spectral.get_mut(i),
                );
            }
            let tones = self.spectral.get_mut(i);
            let place = OSCILLATOR_PLACES[i];
            send(&ways[place], len, &mut raw, |past| {
                route(&block.filters, place, len, past, &mut wet, |out| {
                    oscillator.render(own, other, waves, pitch, velocity, tones, len, out);
                });
            });
        }
        if self.fresh {
            // The single sub voice starts at phase 0 and needs no random numbers.
            self.sub.start(&block.sub, pitch, velocity, || 0, None);
            self.noise.start(&block.noise, velocity, self.age);
        }
        let sub = &mut self.sub;
        send(&ways[SUB_PLACE], len, &mut raw, |past| {
            route(&block.filters, SUB_PLACE, len, past, &mut wet, |out| {
                sub.render(
                    &block.sub, &block.sub, waves, pitch, velocity, None, len, out,
                );
            });
        });
        let noise = &mut self.noise;
        send(&ways[NOISE_PLACE], len, &mut raw, |past| {
            route(&block.filters, NOISE_PLACE, len, past, &mut wet, |out| {
                noise.render(&block.noise, velocity, len, out);
            });
        });
        let ([first, second], halfband) = (&mut self.filters, waves.halfband);
        let ([to_first, to_second], [block_1, block_2]) = (&mut wet, &block.filters);
        send(&ways[FILTER_SOURCES], len, &mut raw, |past| {
            pass_on(block_2, len, past, to_second, |out| {
                first.render(block_1, halfband, pitch, to_first, len, out);
            });
        });
        send(&ways[FILTER_SOURCES + 1], len, &mut raw, |out| {
            second.render(block_2, halfband, pitch, to_second, len, out);
        });
        self.fresh = false;
        self.just_pressed = false;
        let mut levels = [0.0; CONTROL_BLOCK];
        for level in levels.iter_mut().take(len) {
            *level = self.envelope.next(&block.envelope);
        }
        let used = |chain: usize| ways.iter().any(|way| way[chain] != [0.0, 0.0]);
        for (chain, (out, raw)) in out.iter_mut().zip(&raw).enumerate() {
            if !used(chain) {
                continue;
            }
            for (out, raw) in out.iter_mut().zip(raw) {
                for ((x, raw), level) in out.iter_mut().zip(raw).zip(&levels).take(len) {
                    *x += raw * level;
                }
            }
        }
    }
}

/// A row of random numbers that depends only on `seed`.
fn numbers(seed: u64) -> impl FnMut() -> u32 {
    let mut state = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    move || {
        // xorshift64
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state >> 32) as u32
    }
}
