//! One playing note.

use crate::controls::{ControlInput, Controls, OwnControls};
use crate::envelope::{Envelope, EnvelopeRates};
use crate::filter::{Filter, FilterBlock};
use crate::modulation::{
    BlockTime, FreeLfos, Modulation, ModulationState, NoteInput, NoteModulation,
};
use crate::noise::{Noise, NoiseBlock};
use crate::oscillator::{Oscillator, OscillatorBlock, StereoBlock, Waves};
use crate::patch::{Patch, OSCILLATOR_COUNT};
use crate::CONTROL_BLOCK;

/// What all notes share during one control block.
#[derive(Debug, Clone, Copy)]
pub struct VoiceBlock {
    /// Oscillators A and B.
    pub oscillators: [OscillatorBlock; OSCILLATOR_COUNT],
    /// Sub oscillator.
    pub sub: OscillatorBlock,
    /// Noise source.
    pub noise: NoiseBlock,
    /// Filter.
    pub filter: FilterBlock,
    /// Factor for the pitch of all notes: pitch bend and vibrato.
    pub pitch_factor: f32,
    /// Rates of the volume envelope.
    pub envelope: EnvelopeRates,
}

/// A slot that plays one note at a time.
#[derive(Debug, Clone, Copy, Default)]
pub struct Voice {
    note: u8,
    velocity: f32,
    /// Pitch in cycles per sample.
    pitch: f32,
    /// Notes started before this one.
    age: u64,
    /// The key is up and only the pedal holds the note.
    sustained: bool,
    /// The oscillators still have to be set up for a start from silence.
    fresh: bool,
    envelope: Envelope,
    oscillators: [Oscillator; OSCILLATOR_COUNT],
    sub: Oscillator,
    noise: Noise,
    filter: Filter,
    modulation: NoteModulation,
    controls: OwnControls,
}

impl Voice {
    /// Starts a note. If the slot still sounds, the new note takes over its phases and
    /// levels, which avoids a click.
    pub fn press(&mut self, note: u8, velocity: f32, sample_rate: f32, age: u64) {
        // A second press before the first was rendered must not cancel the fresh start.
        if !self.envelope.is_active() {
            self.fresh = true;
            // The other envelopes stood still in silence.
            self.modulation = NoteModulation::default();
        }
        self.note = note;
        self.velocity = velocity;
        self.sustained = false;
        self.pitch = 440.0 * ((f32::from(note) - 69.0) / 12.0).exp2() / sample_rate;
        self.age = age;
        self.envelope.press();
        self.modulation.press();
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

    /// True while the slot plays `note` with its key or the pedal held.
    pub fn holds(&self, note: u8) -> bool {
        self.plays(note) && !self.envelope.is_releasing()
    }

    /// True while the slot plays `note`, held or fading out.
    pub fn plays(&self, note: u8) -> bool {
        self.is_active() && self.note == note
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
        wheel: f32,
        time: &BlockTime,
        patch: &mut Patch,
    ) -> Option<ModulationState> {
        if self.fresh {
            self.controls = OwnControls::default();
        }
        if !modulation.is_used() && !self.controls.is_used() {
            return None;
        }
        let input = self.note_input(wheel);
        Some(
            self.modulation
                .advance(modulation, free, &input, time, patch),
        )
    }

    fn note_input(&self, wheel: f32) -> NoteInput {
        NoteInput {
            amp: self.envelope.level(),
            velocity: self.velocity,
            note: self.note,
            wheel,
        }
    }

    /// The envelopes and LFOs of this note, to go on with them after its end.
    pub fn modulation(&self, wheel: f32) -> (NoteModulation, NoteInput) {
        (self.modulation, self.note_input(wheel))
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
        out: &mut StereoBlock,
    ) {
        if !self.is_active() {
            return;
        }
        let pitch = self.pitch * block.pitch_factor;
        let mut raw: StereoBlock = [[0.0; CONTROL_BLOCK]; 2];
        let mut wet = raw;
        if self.fresh {
            self.filter = Filter::default();
        }
        let velocity = self.velocity;
        // Every oscillator can be modulated by the other one.
        let others = block.oscillators.iter().rev();
        let blocks = block.oscillators.iter().zip(others);
        let mut source = 0;
        for (oscillator, (osc_block, other)) in self.oscillators.iter_mut().zip(blocks) {
            if self.fresh {
                oscillator.start(osc_block, pitch, self.velocity, &mut *random);
            }
            block.filter.route(source, len, &mut raw, &mut wet, |out| {
                oscillator.render(osc_block, other, waves, pitch, velocity, len, out);
            });
            source += 1;
        }
        if self.fresh {
            // The single sub voice starts at phase 0 and needs no random numbers.
            self.sub.start(&block.sub, pitch, self.velocity, || 0);
            self.noise.start(&block.noise, self.velocity, self.age);
        }
        let sub = &mut self.sub;
        block.filter.route(source, len, &mut raw, &mut wet, |out| {
            sub.render(&block.sub, &block.sub, waves, pitch, velocity, len, out);
        });
        let noise = &mut self.noise;
        block
            .filter
            .route(source + 1, len, &mut raw, &mut wet, |out| {
                noise.render(&block.noise, velocity, len, out);
            });
        let (filter, halfband) = (&mut self.filter, waves.halfband);
        filter.render(&block.filter, halfband, pitch, &wet, len, &mut raw);
        self.fresh = false;
        let [raw_left, raw_right] = &raw;
        let [left, right] = out;
        for (((l, r), rl), rr) in left
            .iter_mut()
            .zip(right.iter_mut())
            .zip(raw_left)
            .zip(raw_right)
            .take(len)
        {
            let level = self.envelope.next(&block.envelope);
            *l += rl * level;
            *r += rr * level;
        }
    }
}
