//! Turns settings into what the parts of a note do during one control block.

use crate::buses::CHAINS;
use crate::envelope::EnvelopeRates;
use crate::filter::{FilterBlock, FilterControl, Way};
use crate::fm::Ramp;
use crate::modulation::Part;
use crate::noise::NoiseControl;
use crate::oscillator::{OscillatorControl, Source};
use crate::patch::{Patch, FILTER_COUNT, OSCILLATOR_COUNT, OUTPUTS};
use crate::smoothing::Smoother;
use crate::tables::Tables;
use crate::voice::VoiceBlock;

/// What the parts need besides the settings.
#[derive(Debug, Clone, Copy)]
pub struct ControlInput<'a> {
    /// All wavetables.
    pub tables: &'a Tables,
    /// Samples per second.
    pub sample_rate: f32,
    /// How far to move towards the settings (1 = jump).
    pub coefficient: f32,
    /// Positions in the reshaped cycles of the oscillators.
    pub warped: [Ramp; OSCILLATOR_COUNT],
    /// Factor for the pitch of all notes.
    pub pitch_factor: f32,
}

/// Follows the settings of a sound without steps. There is one for all notes together, and
/// one per note for the parts that are modulated.
#[derive(Debug, Clone, Copy, Default)]
pub struct Controls {
    oscillators: [OscillatorControl; OSCILLATOR_COUNT],
    sub: OscillatorControl,
    noise: NoiseControl,
    filters: [FilterControl; FILTER_COUNT],
    /// Share of every output that goes to each effect chain.
    ways: [[Smoother; CHAINS]; OUTPUTS],
    ways_now: [[f32; CHAINS]; OUTPUTS],
}

impl Controls {
    /// Follows the choice of effect chains.
    fn next_ways(&mut self, outputs: &[usize; OUTPUTS], coefficient: f32) -> [Way; OUTPUTS] {
        std::array::from_fn(|output| {
            let wanted = outputs[output];
            let wanted = if wanted < CHAINS { wanted } else { 0 };
            std::array::from_fn(|chain| {
                let goal = if chain == wanted { 1.0 } else { 0.0 };
                let end = self.ways[output][chain].follow(goal, coefficient);
                let now = &mut self.ways_now[output][chain];
                let start = std::mem::replace(now, end);
                [if coefficient >= 1.0 { end } else { start }, end]
            })
        })
    }

    /// Prepares the next block of all parts.
    pub fn next_block(&mut self, patch: &Patch, input: &ControlInput) -> VoiceBlock {
        VoiceBlock {
            oscillators: std::array::from_fn(|i| {
                next_oscillator(&mut self.oscillators[i], i, patch, input)
            }),
            sub: self.sub.next_block(
                &patch.sub.as_oscillator(),
                Source::table(0),
                Ramp::default(),
                input.coefficient,
            ),
            noise: self.noise.next_block(&patch.noise, input.coefficient),
            filters: std::array::from_fn(|i| next_filter(&mut self.filters[i], i, patch, input)),
            ways: self.next_ways(&patch.outputs, input.coefficient),
            pitch_factor: input.pitch_factor,
            envelope: EnvelopeRates::new(&patch.amp_envelope, input.sample_rate),
        }
    }

    /// Prepares the next block of one part and puts it into `block`.
    pub fn next_part(
        &mut self,
        part: Part,
        patch: &Patch,
        input: &ControlInput,
        block: &mut VoiceBlock,
    ) {
        let coefficient = input.coefficient;
        match part {
            Part::Oscillator(i) => {
                let i = i.min(OSCILLATOR_COUNT - 1);
                block.oscillators[i] = next_oscillator(&mut self.oscillators[i], i, patch, input);
            }
            Part::Sub => {
                let settings = patch.sub.as_oscillator();
                let (source, ramp) = (Source::table(0), Ramp::default());
                block.sub = self.sub.next_block(&settings, source, ramp, coefficient);
            }
            Part::Noise => block.noise = self.noise.next_block(&patch.noise, coefficient),
            Part::Filter(i) => {
                let i = i.min(FILTER_COUNT - 1);
                block.filters[i] = next_filter(&mut self.filters[i], i, patch, input);
            }
            Part::Amp => {
                block.envelope = EnvelopeRates::new(&patch.amp_envelope, input.sample_rate);
            }
            Part::Master | Part::Effects => {}
        }
    }
}

fn next_filter(
    control: &mut FilterControl,
    which: usize,
    patch: &Patch,
    input: &ControlInput,
) -> FilterBlock {
    control.next_block(
        &patch.filters[which],
        &patch.filter_inputs(which),
        input.sample_rate,
        input.coefficient,
    )
}

fn next_oscillator(
    control: &mut OscillatorControl,
    which: usize,
    patch: &Patch,
    input: &ControlInput,
) -> crate::oscillator::OscillatorBlock {
    let settings = &patch.oscillators;
    let source = Source::of(which, settings, input.tables);
    let warped = input.warped[which];
    control.next_block(&settings[which], source, warped, input.coefficient)
}

/// The controls of a note for the parts that are modulated.
#[derive(Debug, Clone, Copy, Default)]
pub struct OwnControls {
    controls: Controls,
    /// Which of [`NOTE_PARTS`] use them. A part keeps them until the end of the note, also
    /// when its last assignment is removed; switching would click.
    used: [bool; NOTE_PARTS.len()],
}

/// The parts that every note has.
const NOTE_PARTS: [Part; 8] = [
    Part::Oscillator(0),
    Part::Oscillator(1),
    Part::Oscillator(2),
    Part::Sub,
    Part::Noise,
    Part::Filter(0),
    Part::Filter(1),
    Part::Amp,
];

impl OwnControls {
    /// True if a part has its own.
    pub fn is_used(&self) -> bool {
        self.used.contains(&true)
    }

    /// Takes own controls for the parts for which `moves` is true. They go on from the
    /// `shared` ones.
    pub fn take(&mut self, shared: &Controls, moves: impl Fn(Part) -> bool) {
        for (used, part) in self.used.iter_mut().zip(NOTE_PARTS) {
            if *used || !moves(part) {
                continue;
            }
            *used = true;
            let own = &mut self.controls;
            match part {
                Part::Oscillator(i) => {
                    let i = i.min(OSCILLATOR_COUNT - 1);
                    own.oscillators[i] = shared.oscillators[i];
                }
                Part::Sub => own.sub = shared.sub,
                Part::Noise => own.noise = shared.noise,
                Part::Filter(i) => {
                    let i = i.min(FILTER_COUNT - 1);
                    own.filters[i] = shared.filters[i];
                }
                Part::Amp | Part::Master | Part::Effects => {}
            }
        }
    }

    /// Replaces the own parts in a copy of the shared block.
    pub fn next_block(
        &mut self,
        shared: &VoiceBlock,
        patch: &Patch,
        input: &ControlInput,
    ) -> VoiceBlock {
        let mut block = *shared;
        for (used, part) in self.used.iter().zip(NOTE_PARTS) {
            if *used {
                self.controls.next_part(part, patch, input, &mut block);
            }
        }
        block
    }
}
