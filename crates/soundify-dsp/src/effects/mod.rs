//! The effects behind the notes, in an order that can be changed.

mod compressor;
mod convolver;
mod delay;
mod distortion;
mod equalizer;
mod hyper;
pub(crate) mod parts;
mod phaser;
mod reverb;
mod shifter;
mod sweep;
#[cfg(test)]
mod tests;
mod utility;

use std::sync::Arc;

use crate::oscillator::StereoBlock;
use crate::room::{Room, MAX_ROOM_SECONDS};
use parts::{blend, Glide, Time};

pub use compressor::CompressorSettings;
pub use convolver::ConvolverSettings;
pub use delay::{DelaySettings, DELAY_MODES};
pub use distortion::{DistortionSettings, DISTORTION_TYPES};
pub use equalizer::{BandSettings, EqualizerSettings, BAND_TYPES};
pub use hyper::{HyperSettings, MAX_COPIES};
pub use parts::Speed;
pub use phaser::PhaserSettings;
pub use reverb::{ReverbSettings, REVERB_TYPES};
pub use shifter::{ShifterSettings, SHIFTER_MODES};
pub use sweep::{ChorusSettings, FlangerSettings};
pub use utility::UtilitySettings;

/// Names of the effects, in the order in which they stand at the start. Their places are
/// part of saved sounds: never reorder, add new ones at the end.
pub const EFFECT_NAMES: [&str; EFFECTS] = [
    "Hyper",
    "Distortion",
    "Flanger",
    "Phaser",
    "Chorus",
    "Delay",
    "Compressor",
    "Reverb",
    "EQ",
    "Shifter",
    "Utility",
    "Convolver",
];
/// Number of effects.
pub const EFFECTS: usize = 12;
const DELAY: usize = 5;
const CONVOLVER: usize = 11;

/// Below this level an effect counts as silent.
pub(crate) const SILENCE: f32 = 1.0e-6;
/// An effect without echoes is over after this many seconds of silence.
const SHORT_WAIT: f32 = 0.6;
/// Time to fade out before the order changes, and to fade in again.
const DIP_SECONDS: f32 = 0.004;

/// Settings of all effects.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EffectSettings {
    /// Which effects are on, by their place in [`EFFECT_NAMES`].
    pub enabled: [bool; EFFECTS],
    /// The effects from the first to the last, as [`effect_order`] reads them.
    pub order: [usize; EFFECTS],
    /// Hyper and Dimension.
    pub hyper: HyperSettings,
    /// Distortion.
    pub distortion: DistortionSettings,
    /// Flanger.
    pub flanger: FlangerSettings,
    /// Phaser.
    pub phaser: PhaserSettings,
    /// Chorus.
    pub chorus: ChorusSettings,
    /// Delay.
    pub delay: DelaySettings,
    /// Compressor.
    pub compressor: CompressorSettings,
    /// Reverb.
    pub reverb: ReverbSettings,
    /// Equalizer.
    pub equalizer: EqualizerSettings,
    /// Frequency shifter.
    pub shifter: ShifterSettings,
    /// Utility.
    pub utility: UtilitySettings,
    /// Convolver.
    pub convolver: ConvolverSettings,
}

impl Default for EffectSettings {
    /// All off.
    fn default() -> Self {
        let speed = Speed {
            synced: false,
            hertz: 0.5,
            beats: 4.0,
        };
        let band = |frequency| BandSettings {
            kind: 0,
            frequency,
            quality: 0.2,
            gain: 1.0,
        };
        Self {
            enabled: [false; EFFECTS],
            order: std::array::from_fn(|i| i),
            hyper: HyperSettings {
                rate: 1.0,
                detune: 0.25,
                copies: 4,
                mix: 0.5,
                size: 0.5,
                dimension: 0.3,
            },
            distortion: DistortionSettings {
                kind: 0,
                drive: 0.25,
                tone: 20_000.0,
                mix: 1.0,
            },
            flanger: FlangerSettings {
                speed,
                depth: 0.5,
                feedback: 0.5,
                phase: 0.5,
                mix: 0.5,
            },
            phaser: PhaserSettings {
                speed,
                depth: 0.5,
                frequency: 800.0,
                feedback: 0.5,
                phase: 0.5,
                mix: 0.5,
            },
            chorus: ChorusSettings {
                speed,
                delay: 0.008,
                depth: 0.3,
                feedback: 0.0,
                high_cut: 12_000.0,
                mix: 0.5,
            },
            delay: DelaySettings {
                mode: 0,
                synced: true,
                seconds: [0.375; 2],
                beats: [1.0; 2],
                feedback: 0.4,
                frequency: 1_000.0,
                width: 0.6,
                mix: 0.3,
            },
            compressor: CompressorSettings {
                multiband: false,
                threshold: 0.125,
                ratio: 4.0,
                attack: 0.01,
                release: 0.1,
                gain: 1.0,
                bands: [1.0; 3],
                mix: 1.0,
            },
            reverb: ReverbSettings {
                kind: 0,
                size: 0.5,
                decay: 2.0,
                wait: 0.01,
                low_cut: 100.0,
                high_cut: 8_000.0,
                width: 1.0,
                mix: 0.25,
            },
            equalizer: EqualizerSettings {
                bands: [band(200.0), band(4_000.0)],
            },
            shifter: ShifterSettings {
                mode: 0,
                shift: 5.0,
                feedback: 0.0,
                delay: 0.01,
                mix: 0.5,
            },
            utility: UtilitySettings {
                gain: 1.0,
                pan: 0.0,
                width: 1.0,
                bass_mono: 20.0,
                invert: [false; 2],
            },
            convolver: ConvolverSettings {
                length: 1.0,
                wait: 0.0,
                low_cut: 100.0,
                high_cut: 12_000.0,
                width: 1.0,
                mix: 0.25,
            },
        }
    }
}

/// Every effect once, in the order of `slots`. An effect that stands there twice counts the
/// first time, missing ones follow at the end.
pub fn effect_order(slots: &[usize; EFFECTS]) -> [usize; EFFECTS] {
    let mut order = [EFFECTS; EFFECTS];
    let mut count = 0;
    for effect in slots.iter().copied().chain(0..EFFECTS) {
        if effect < EFFECTS && !order.contains(&effect) {
            if let Some(place) = order.get_mut(count) {
                *place = effect;
                count += 1;
            }
        }
    }
    order
}

/// An effect in the rack. Everything but its creation is real-time safe.
trait Effect {
    /// Changes `time.len` samples of the block.
    fn process(&mut self, settings: &EffectSettings, block: &mut StereoBlock, time: &Time);

    /// Forgets all earlier sound. The settings may keep gliding from where they were.
    fn clear(&mut self);
}

/// All effects with their echoes and tails.
#[derive(Debug, Clone)]
pub struct Rack {
    hyper: hyper::Hyper,
    distortion: distortion::Distortion,
    flanger: sweep::Sweep,
    phaser: phaser::Phaser,
    chorus: sweep::Sweep,
    delay: delay::Delay,
    compressor: compressor::Compressor,
    reverb: reverb::Reverb,
    equalizer: equalizer::Equalizer,
    shifter: shifter::Shifter,
    utility: utility::Utility,
    convolver: convolver::Convolver,
    /// Share of every effect: moves from 0 to 1 when it is switched on. At 0 it is not
    /// computed.
    shares: [Glide; EFFECTS],
    order: [usize; EFFECTS],
    /// Loudness, for the moment in which the order changes.
    dip: Glide,
    /// Seconds without sound going in or coming out.
    quiet: f32,
    rings: bool,
    /// Sound went past while all effects were off.
    passes: bool,
}

impl Rack {
    /// Allocates the memory for all echoes.
    pub fn new(sample_rate: f32) -> Self {
        Self {
            hyper: hyper::Hyper::new(sample_rate),
            distortion: distortion::Distortion::new(),
            flanger: sweep::Sweep::new(sweep::Kind::Flanger, sample_rate),
            phaser: Default::default(),
            chorus: sweep::Sweep::new(sweep::Kind::Chorus, sample_rate),
            delay: delay::Delay::new(sample_rate),
            compressor: Default::default(),
            reverb: reverb::Reverb::new(sample_rate),
            equalizer: Default::default(),
            shifter: shifter::Shifter::new(sample_rate),
            utility: Default::default(),
            convolver: convolver::Convolver::new(sample_rate),
            shares: Default::default(),
            order: std::array::from_fn(|i| i),
            dip: Glide::at(1.0),
            quiet: 0.0,
            rings: false,
            passes: false,
        }
    }

    /// Chooses the room of the convolver. The caller keeps it as long as this may hold it.
    pub fn set_room(&mut self, room: &Option<Arc<Room>>) {
        self.convolver.set_room(room);
    }

    /// Whether something still sounds after the notes have ended.
    pub fn rings(&self) -> bool {
        self.rings
    }

    /// Silences all echoes at once.
    pub fn clear(&mut self) {
        (0..EFFECTS).for_each(|i| self.effect(i).clear());
        self.dip = Glide::at(1.0);
        self.rings = false;
        self.passes = false;
    }

    fn effect(&mut self, which: usize) -> &mut dyn Effect {
        match which {
            0 => &mut self.hyper,
            1 => &mut self.distortion,
            2 => &mut self.flanger,
            3 => &mut self.phaser,
            4 => &mut self.chorus,
            DELAY => &mut self.delay,
            6 => &mut self.compressor,
            7 => &mut self.reverb,
            8 => &mut self.equalizer,
            9 => &mut self.shifter,
            10 => &mut self.utility,
            _ => &mut self.convolver,
        }
    }

    /// Sends a block of `len` samples through the effects that are on. `coefficient` is how
    /// far to move towards the settings.
    pub fn process(
        &mut self,
        settings: &EffectSettings,
        block: &mut StereoBlock,
        len: usize,
        sample_rate: f32,
        tempo: f32,
        coefficient: f32,
    ) {
        let used = |share: &Glide, on: bool| on || share.now() > 0.0;
        let mut effects = self.shares.iter().zip(settings.enabled);
        if len == 0 || !effects.any(|(share, on)| used(share, on)) {
            self.rings = false;
            self.dip = Glide::at(1.0);
            self.passes = peak(block, len) > SILENCE;
            self.order = effect_order(&settings.order);
            return;
        }
        // After silence, the settings apply at once.
        let start = !self.rings && !self.passes;
        self.passes = false;
        let time = Time {
            len,
            sample_rate,
            tempo,
            coefficient: if start { 1.0 } else { coefficient },
        };
        let loud = peak(block, len);
        self.change_order(settings, &time);
        let fade = self.dip;
        for which in self.order {
            let (Some(share), Some(on)) = (self.shares.get_mut(which), settings.enabled.get(which))
            else {
                continue;
            };
            let was_off = share.now() <= 0.0;
            if was_off && !on {
                continue;
            }
            share.follow(if *on { 1.0 } else { 0.0 }, &time);
            let mut share = *share;
            let mut time = time;
            if was_off {
                self.effect(which).clear();
                time.coefficient = 1.0;
            }
            // Also in front of every effect, or a new order would put a jump into its echoes.
            dim(block, fade, len);
            let dry = *block;
            self.effect(which).process(settings, block, &time);
            let steady = share.is_steady_at(1.0);
            for i in 0..len {
                let share = share.next();
                if !steady {
                    for (wet, dry) in block.iter_mut().zip(&dry) {
                        wet[i] = blend(dry[i], wet[i], share);
                    }
                }
            }
            self.shares[which] = share;
        }
        dim(block, fade, len);
        self.dip.next_block(&time);
        self.watch(settings, loud.max(peak(block, len)), block, &time);
    }

    /// Takes a new order over. If that changes the sound, at a moment without sound.
    fn change_order(&mut self, settings: &EffectSettings, time: &Time) {
        let wanted = effect_order(&settings.order);
        let on = |which: &usize| {
            let share = self.shares.get(*which).map_or(0.0, Glide::now);
            share > 0.0 || settings.enabled.get(*which) == Some(&true)
        };
        let same = wanted
            .iter()
            .filter(|w| on(w))
            .eq(self.order.iter().filter(|w| on(w)));
        let step = time.len as f32 / (DIP_SECONDS * time.sample_rate);
        if same || time.coefficient >= 1.0 || self.dip.now() <= 0.0 {
            self.order = wanted;
            self.dip.aim((self.dip.now() + step).min(1.0), time);
        } else {
            self.dip.aim((self.dip.now() - step).max(0.0), time);
        }
        if time.coefficient >= 1.0 {
            self.dip = Glide::default();
            self.dip.follow(1.0, time);
        }
    }

    /// Notices when everything has faded away, and never lets broken numbers out.
    fn watch(
        &mut self,
        settings: &EffectSettings,
        loud: f32,
        block: &mut StereoBlock,
        time: &Time,
    ) {
        if !loud.is_finite() {
            *block = Default::default();
            self.clear();
            return;
        }
        self.quiet = if loud > SILENCE {
            0.0
        } else {
            self.quiet + time.len as f32 / time.sample_rate
        };
        let mut wait = SHORT_WAIT;
        if settings.enabled[DELAY] {
            wait += delay::LONGEST;
        }
        if settings.enabled[CONVOLVER] {
            // A room may be silent for long before it answers.
            wait += MAX_ROOM_SECONDS;
        }
        self.rings = self.quiet < wait;
    }
}

/// Changes the loudness of a block.
fn dim(block: &mut StereoBlock, mut gain: Glide, len: usize) {
    if gain.is_steady_at(1.0) {
        return;
    }
    for i in 0..len {
        let gain = gain.next();
        block.iter_mut().for_each(|side| side[i] *= gain);
    }
}

/// Loudest sample of a block; not finite if any sample is not.
pub(crate) fn peak(block: &StereoBlock, len: usize) -> f32 {
    let samples = block.iter().flat_map(|side| side.iter().take(len));
    samples.fold(0.0, |peak, s| {
        // `max` would hide a NaN.
        if s.is_finite() {
            peak.max(s.abs())
        } else {
            f32::INFINITY
        }
    })
}
