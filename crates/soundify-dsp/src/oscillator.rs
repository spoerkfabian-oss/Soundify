//! Wavetable oscillator with unison.

use crate::fm::{fm_depth, Fm, FmInput, Ramp};
use crate::halfband::{Halfband, DOUBLE_BLOCK};
use crate::patch::{OscillatorSettings, MODULATORS, OSCILLATOR_COUNT};
use crate::sampler::{SampleBlock, SampleControl, Sampler, Voices};
use crate::smoothing::Smoother;
use crate::spectral::Spectral;
use crate::tables::{SampleRef, TableRef, Tables};
use crate::warp::{WarpMode, WarpedCycle};
use crate::wavetable::{Between, Reader, Wavetable, LANES};
use crate::zone_player::ZonePlayer;
use crate::CONTROL_BLOCK;

/// Most unison voices per oscillator.
pub const MAX_UNISON: usize = 16;

/// Stereo output of one control block.
pub type StereoBlock = [[f32; CONTROL_BLOCK]; 2];

/// Gain per side.
pub type Gains = [f32; 2];

/// A waveform an oscillator can read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wave {
    /// A wavetable as it is.
    Table(TableRef),
    /// The reshaped cycle of an oscillator.
    Warped(usize),
    /// A recording, played through.
    Sample(SampleRef),
    /// A recording, cut into grains.
    Grains(SampleRef),
    /// The tones of an own recording.
    Spectral(SampleRef),
    /// An instrument of many recordings.
    Instrument(SampleRef),
}

/// What an oscillator plays. A change of it is faded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Source {
    wave: Wave,
    /// The wave of the other oscillator that modulates the frequency.
    modulator: Option<Wave>,
    /// How it modulates: FM, Ring or not at all.
    warps: [WarpMode; 2],
}

impl Source {
    /// What oscillator `which` plays with these settings.
    pub fn of(
        which: usize,
        oscillators: &[OscillatorSettings; OSCILLATOR_COUNT],
        tables: &Tables,
    ) -> Self {
        let which = which.min(OSCILLATOR_COUNT - 1);
        let modulator = MODULATORS[which];
        let (own, other) = (&oscillators[which], &oscillators[modulator]);
        let wave = |which: usize, s: &OscillatorSettings| {
            if s.reshapes_cycle() {
                Wave::Warped(which)
            } else {
                Wave::Table(tables.choose(which, s))
            }
        };
        let recording = tables.newest_sample(which);
        match own.kind {
            0 => {}
            1 => return Self::plain(Wave::Sample(recording)),
            2 => return Self::plain(Wave::Grains(recording)),
            3 => return Self::plain(Wave::Spectral(recording)),
            _ => return Self::plain(Wave::Instrument(tables.newest_instrument(which))),
        }
        Self {
            wave: wave(which, own),
            modulator: own.is_modulated().then(|| wave(modulator, other)),
            warps: [own.warp, own.warp_2].map(|w| match w {
                WarpMode::Fm | WarpMode::Ring => w,
                _ => WarpMode::Off,
            }),
        }
    }

    /// Only a built-in table.
    pub fn table(index: usize) -> Self {
        Self::plain(Wave::Table(TableRef::BuiltIn(index)))
    }

    fn plain(wave: Wave) -> Self {
        Self {
            wave,
            modulator: None,
            warps: [WarpMode::Off; 2],
        }
    }
}

/// All waveforms and helpers that the notes share.
#[derive(Debug, Clone, Copy)]
pub struct Waves<'a> {
    /// All wavetables.
    pub tables: &'a Tables,
    /// The reshaped cycles of the oscillators.
    pub warped: &'a [WarpedCycle; OSCILLATOR_COUNT],
    /// Filter for the double sample rate.
    pub halfband: &'a Halfband,
    /// Samples per second of the output.
    pub sample_rate: f32,
}

impl<'a> Waves<'a> {
    fn get(&self, wave: Wave) -> Option<&'a Wavetable> {
        match wave {
            Wave::Table(table) => self.tables.get(table),
            Wave::Warped(which) => self.warped.get(which).map(WarpedCycle::table),
            Wave::Sample(_) | Wave::Grains(_) | Wave::Spectral(_) | Wave::Instrument(_) => None,
        }
    }
}

/// What one oscillator does during one control block. Computed once and shared by all notes.
#[derive(Debug, Clone, Copy)]
pub struct OscillatorBlock {
    source: Source,
    /// Position in unwarped tables.
    position: Ramp,
    /// Position in the reshaped cycle.
    warped_position: Ramp,
    /// Strengths of the warps for frequency modulation (in cycles) and as they are.
    fm_depths: [Ramp; 2],
    amounts: [Ramp; 2],
    /// Pitch factor against the played note without unison detune.
    ratio: f32,
    /// Pitch factor against the played note, per unison voice.
    ratios: [f32; MAX_UNISON],
    /// Gains per unison voice; zero for voices that are not in use.
    gains: [Gains; MAX_UNISON],
    /// Unison voices in use.
    count: usize,
    sample: SampleBlock,
}

impl OscillatorBlock {
    /// Gains of the unison voices for a note with this pitch (cycles per sample).
    fn note_gains(&self, note: f32, velocity: f32) -> [Gains; MAX_UNISON] {
        let mut gains = self.gains;
        for (gains, ratio) in gains.iter_mut().zip(&self.ratios) {
            // Tones above half the sample rate cannot be played. They fade out shortly
            // before, where nobody hears them any more.
            let audible = ((HIGHEST_PITCH - note * ratio) * 20.0).clamp(0.0, 1.0);
            *gains = gains.map(|g| g * velocity * audible);
        }
        gains
    }

    fn position_in(&self, wave: Wave) -> Ramp {
        match wave {
            Wave::Table(_) => self.position,
            _ => self.warped_position,
        }
    }
}

/// Fastest tone, in cycles per sample.
const HIGHEST_PITCH: f32 = 0.5;

/// Follows the settings of one oscillator without steps.
#[derive(Debug, Clone, Copy, Default)]
pub struct OscillatorControl {
    position: Smoother,
    fine: Smoother,
    detune: Smoother,
    blend: Smoother,
    width: Smoother,
    pan: Smoother,
    level: Smoother,
    fm_depths: [Smoother; 2],
    amounts: [Smoother; 2],
    sample: SampleControl,
    last_position: f32,
    last_fm_depths: [f32; 2],
    last_amounts: [f32; 2],
}

impl OscillatorControl {
    /// Prepares the next block. `coefficient` is how far to move towards the settings
    /// (1 = jump). `warped_position` is the position in the reshaped cycle.
    pub fn next_block(
        &mut self,
        s: &OscillatorSettings,
        source: Source,
        warped_position: Ramp,
        coefficient: f32,
    ) -> OscillatorBlock {
        let position = self.position.follow(s.position, coefficient);
        let ramp = |last: &mut f32, to: f32| {
            let last = std::mem::replace(last, to);
            let from = if coefficient >= 1.0 { to } else { last };
            Ramp { from, to }
        };
        let position = ramp(&mut self.last_position, position);
        let warps = s.warps();
        let fm_depths = std::array::from_fn(|i| {
            let depth = self.fm_depths[i].follow(fm_depth(warps[i].1), coefficient);
            ramp(&mut self.last_fm_depths[i], depth)
        });
        let amounts = std::array::from_fn(|i| {
            let amount = self.amounts[i].follow(warps[i].1, coefficient);
            ramp(&mut self.last_amounts[i], amount)
        });
        let fine = self
            .fine
            .follow(s.fine_cents + 100.0 * s.pitch, coefficient);
        let cents = fine + 100.0 * s.semitone_shift();
        let detune = self.detune.follow(s.detune_cents, coefficient);
        let blend = self.blend.follow(s.blend, coefficient);
        let width = self.width.follow(s.width, coefficient);
        let pan = self.pan.follow(s.pan, coefficient);
        let level = self
            .level
            .follow(if s.enabled { s.level } else { 0.0 }, coefficient);

        let count = s.unison.clamp(1, MAX_UNISON);
        let mut block = OscillatorBlock {
            source,
            position,
            warped_position,
            fm_depths,
            amounts,
            ratio: (cents / 1200.0).exp2(),
            ratios: [1.0; MAX_UNISON],
            gains: [[0.0; 2]; MAX_UNISON],
            count,
            sample: self.sample.next_block(&s.sample, coefficient),
        };
        // Unison voices have unrelated phases, so their powers add up, not their levels.
        let power: f32 = (0..count)
            .map(|i| voice_level(i, count, blend).powi(2))
            .sum();
        let level = level / power.max(1.0e-6).sqrt();
        for (i, (ratio, gains)) in block.ratios.iter_mut().zip(&mut block.gains).enumerate() {
            // Voices not in use stay at the edge: they may still fade out there.
            let place = place(i, count).min(1.0);
            *ratio = ((cents + place * detune) / 1200.0).exp2();
            if i < count {
                // A low voice and its high partner go to opposite sides; every other pair is
                // swapped, so both sides get low and high voices.
                let pair = i.min(count - 1 - i);
                let side = if pair % 2 == 0 { place } else { -place };
                let [left, right] = pan_gains(pan + side * width * (1.0 - pan.abs()));
                let level = level * voice_level(i, count, blend);
                *gains = [left * level, right * level];
            }
        }
        block
    }
}

/// Where unison voice `i` of `count` sits, from -1 (lowest) to 1 (highest).
fn place(i: usize, count: usize) -> f32 {
    if count < 2 {
        0.0
    } else {
        2.0 * i as f32 / (count - 1) as f32 - 1.0
    }
}

/// The one or two centre voices are always at full level, the others follow `blend`.
fn voice_level(i: usize, count: usize, blend: f32) -> f32 {
    if i == count / 2 || i == (count - 1) / 2 {
        1.0
    } else {
        blend
    }
}

/// Constant-power panning: both sides are 3 dB down in the centre.
fn pan_gains(pan: f32) -> Gains {
    let angle = (pan.clamp(-1.0, 1.0) + 1.0) * std::f32::consts::FRAC_PI_4;
    [angle.cos(), angle.sin()]
}

/// The state of one oscillator in one note.
#[derive(Debug, Clone, Copy)]
pub struct Oscillator {
    /// The whole `u32` range is one cycle, so phases wrap by themselves and never lose
    /// precision.
    phases: [u32; MAX_UNISON],
    gains: [Gains; MAX_UNISON],
    /// Mip levels used in the last block; none after a start or a switch.
    levels: [Option<usize>; MAX_UNISON],
    source: Source,
    fm: Fm,
    sampler: Sampler,
    zones: ZonePlayer,
    /// Counts the notes, for zones that take turns.
    turn: u32,
    /// The key was pressed again: a recording has to start over.
    again: bool,
}

impl Default for Oscillator {
    fn default() -> Self {
        Self {
            phases: [0; MAX_UNISON],
            gains: [[0.0; 2]; MAX_UNISON],
            levels: [None; MAX_UNISON],
            source: Source::table(0),
            fm: Fm::default(),
            sampler: Sampler::default(),
            zones: ZonePlayer::default(),
            turn: 0,
            again: false,
        }
    }
}

impl Oscillator {
    /// Gets ready for a note that starts from silence. A single voice always starts at the
    /// same phase, which gives every note the same attack; unison voices start anywhere,
    /// also those not in use yet: if they came in together later, they would add up to a
    /// loud burst.
    pub fn start(
        &mut self,
        block: &OscillatorBlock,
        note: f32,
        velocity: f32,
        mut random: impl FnMut() -> u32,
        spectral: Option<&mut Spectral>,
    ) {
        for phase in &mut self.phases {
            *phase = random();
        }
        if let (1, Some(first)) = (block.count, self.phases.first_mut()) {
            *first = 0;
        }
        self.gains = block.note_gains(note, velocity);
        self.levels = [None; MAX_UNISON];
        self.source = block.source;
        self.fm.start();
        self.sampler.start(self.phases[1]);
        self.zones.start(self.phases[1], self.turn);
        if let Some(spectral) = spectral {
            spectral.start(self.phases[1]);
        }
        self.again = false;
    }

    /// Call when a key is pressed while its note still sounds. Waves go on, recordings start
    /// over.
    pub fn press_again(&mut self, turn: u32) {
        self.turn = turn;
        self.again = true;
    }

    /// Tells how many semitones a glide is away from the played key.
    pub fn set_glide(&mut self, semitones: f32) {
        self.zones.glide = semitones;
    }

    /// Adds `len` samples (at most a control block) to `out`. `other` is the block of the
    /// oscillator that can modulate this one, `note` the played pitch in cycles per sample.
    #[allow(clippy::too_many_arguments)]
    pub fn render(
        &mut self,
        block: &OscillatorBlock,
        other: &OscillatorBlock,
        waves: &Waves,
        note: f32,
        velocity: f32,
        mut spectral: Option<&mut Spectral>,
        len: usize,
        out: &mut StereoBlock,
    ) {
        const SILENCE: [Gains; MAX_UNISON] = [[0.0; 2]; MAX_UNISON];
        let rests = self.gains == SILENCE && block.gains == SILENCE && !self.again;
        if rests && self.source == block.source && !self.fm.rings() {
            // Switched off. The next sound starts without what was played before.
            self.levels = [None; MAX_UNISON];
            self.fm.forget_levels();
            return;
        }
        // Switching the source would click: fade out in this block, switch, fade in in the
        // next.
        let recorded = matches!(
            self.source.wave,
            Wave::Sample(_) | Wave::Grains(_) | Wave::Spectral(_) | Wave::Instrument(_)
        );
        let again = std::mem::take(&mut self.again) && recorded;
        let switching = self.source != block.source || again;
        let targets = if switching {
            [[0.0; 2]; MAX_UNISON]
        } else {
            block.note_gains(note, velocity)
        };
        let from = std::mem::replace(&mut self.gains, targets);
        let Source {
            wave,
            modulator,
            warps,
        } = self.source;
        // Both warps can do the same.
        let strength = |ramps: &[Ramp; 2], mode| {
            let used = ramps.iter().zip(warps).filter(|(_, w)| *w == mode);
            used.fold(Ramp::default(), |sum, (ramp, _)| Ramp {
                from: (sum.from + ramp.from).min(1.0),
                to: (sum.to + ramp.to).min(1.0),
            })
        };
        let silent = from == targets && targets == [[0.0; 2]; MAX_UNISON];
        let tones = spectral.as_deref_mut();
        if let (Wave::Spectral(sample), Some(tones), false) = (wave, tones, silent) {
            if let Some(sample) = waves.tables.sample(sample) {
                let voices = Voices {
                    ratios: &block.ratios,
                    from: &from,
                    to: &targets,
                    count: block.count,
                };
                let (s, rate) = (&block.sample, waves.sample_rate);
                tones.render(sample, s, &voices, note, rate, len, out);
                self.fm.finish(waves.halfband, len, out);
                if switching {
                    self.switch(block, spectral);
                }
                return;
            }
        }
        if let (Wave::Instrument(instrument), false) = (wave, silent) {
            if let Some(instrument) = waves.tables.instrument(instrument) {
                let voices = Voices {
                    ratios: &block.ratios,
                    from: &from,
                    to: &targets,
                    count: block.count,
                };
                let mut sound = [[0.0; DOUBLE_BLOCK]; 2];
                self.zones.play(
                    instrument,
                    &block.sample,
                    &voices,
                    [note, velocity],
                    waves.sample_rate,
                    len,
                    out,
                    &mut sound,
                );
                self.fm.add(waves.halfband, &sound, len, out);
                if switching {
                    self.switch(block, spectral);
                }
                return;
            }
        }
        if let (Wave::Sample(sample) | Wave::Grains(sample), false) = (wave, silent) {
            if let Some(sample) = waves.tables.sample(sample) {
                let voices = Voices {
                    ratios: &block.ratios,
                    from: &from,
                    to: &targets,
                    count: block.count,
                };
                let mut sound = [[0.0; DOUBLE_BLOCK]; 2];
                let (sampler, s, double) = (&mut self.sampler, &block.sample, 2 * len);
                if matches!(wave, Wave::Grains(_)) {
                    sampler.cloud(
                        sample,
                        s,
                        &voices,
                        note,
                        waves.sample_rate,
                        double,
                        &mut sound,
                    );
                } else {
                    sampler.play(sample, s, &voices, note, double, &mut sound);
                }
                self.fm.add(waves.halfband, &sound, len, out);
                if switching {
                    self.switch(block, spectral);
                }
                return;
            }
        }
        let table = waves.get(wave).filter(|_| !silent);
        let position = block.position_in(wave);
        let modulator = modulator.and_then(|m| Some((waves.get(m)?, other.position_in(m))));
        // A voice that was faster than the highest pitch only fades out.
        let highest_ratio = HIGHEST_PITCH / note.max(1.0e-9);
        let voices = self
            .phases
            .iter_mut()
            .zip(&block.ratios)
            .zip(from.iter().zip(&targets))
            .map(|((phase, ratio), (from, to))| UnisonVoice {
                phase,
                ratio: ratio.min(highest_ratio),
                from: *from,
                to: *to,
            });
        match (table, modulator) {
            (Some(table), Some(modulator)) => {
                let input = FmInput {
                    carrier: (table, position),
                    modulator,
                    depth: strength(&block.fm_depths, WarpMode::Fm),
                    ring: warps
                        .contains(&WarpMode::Ring)
                        .then(|| strength(&block.amounts, WarpMode::Ring)),
                    pitch: note,
                    modulator_pitch: note * other.ratio,
                };
                // Voices not in use have the ratios of those in use.
                let highest = block.ratios.iter().copied().fold(0.0, f32::max);
                let highest = highest.min(highest_ratio);
                let voices = voices.filter(UnisonVoice::sounds);
                self.fm
                    .render(&input, voices, highest, waves.halfband, len, out);
            }
            (table, _) => {
                if let Some(table) = table {
                    // Every voice keeps its own level, also while others are silent.
                    let voices = voices.zip(&mut self.levels);
                    let voices = voices.filter_map(|(voice, level)| {
                        if voice.from == [0.0; 2] {
                            // Nobody hears a change now, and the pitch may have jumped.
                            *level = None;
                        }
                        voice.sounds().then_some((voice, level))
                    });
                    render_plain(table, position, voices, note, len, out);
                }
                self.fm.finish(waves.halfband, len, out);
                if silent {
                    self.fm.forget_levels();
                }
            }
        }
        if switching {
            self.switch(block, spectral);
        }
    }

    /// Goes on with another source, while nothing is heard.
    fn switch(&mut self, block: &OscillatorBlock, spectral: Option<&mut Spectral>) {
        self.source = block.source;
        self.fm.forget_levels();
        self.levels = [None; MAX_UNISON];
        self.sampler.start(self.phases[1]);
        self.zones.start(self.phases[1], self.turn);
        if let Some(spectral) = spectral {
            spectral.start(self.phases[1]);
        }
    }
}

/// One unison voice during a block.
pub struct UnisonVoice<'a> {
    /// The whole `u32` range is one cycle.
    pub phase: &'a mut u32,
    /// Pitch factor against the played note.
    pub ratio: f32,
    /// Gains at the start.
    pub from: Gains,
    /// Gains at the end.
    pub to: Gains,
}

impl UnisonVoice<'_> {
    fn sounds(&self) -> bool {
        self.from != [0.0; 2] || self.to != [0.0; 2]
    }
}

/// Adds unison voices that read `table` at the normal sample rate. With each voice comes the
/// mip level it used last.
fn render_plain<'a>(
    table: &Wavetable,
    position: Ramp,
    voices: impl Iterator<Item = (UnisonVoice<'a>, &'a mut Option<usize>)>,
    note: f32,
    len: usize,
    out: &mut StereoBlock,
) {
    let per_sample = 1.0 / len.max(1) as f32;
    for (mut voice, level) in voices {
        let pitch = note * voice.ratio;
        let reader = Reader::new(table, level, table.level(pitch));
        let from = reader.new.frame_position(position.from);
        let to = reader.new.frame_position(position.to);
        let frame = Ramp { from, to };
        if reader.is_changing() {
            let read = |phase, frame, i| reader.read(phase, frame, i as f32 * per_sample);
            add_voice(&mut voice, pitch, frame, read, len, out);
        } else if let Some(frames) = reader.new.between(from, to) {
            // The usual cases, without a decision per sample.
            let shifts = [0; CONTROL_BLOCK];
            let morph = Ramp {
                from: from - frames.frame,
                to: to - frames.frame,
            };
            let step = (pitch * 4_294_967_296.0) as u32;
            add_together(&mut voice, step, &frames, morph, &shifts, len, out);
        } else {
            let read = |phase, frame, _| reader.new.read(phase, frame);
            add_voice(&mut voice, pitch, frame, read, len, out);
        }
    }
}

/// Adds one voice that stays between two frames. `morph` is the way from the lower to the
/// upper one. `shifts` are added to the phase.
#[inline]
pub(crate) fn add_together<const N: usize>(
    voice: &mut UnisonVoice,
    step: u32,
    frames: &Between,
    morph: Ramp,
    shifts: &[u32; N],
    len: usize,
    out: &mut [[f32; N]; 2],
) {
    if morph == Ramp::default() {
        add_lanes::<N, false>(voice, step, frames, morph, shifts, len, out);
    } else {
        add_lanes::<N, true>(voice, step, frames, morph, shifts, len, out);
    }
}

fn add_lanes<const N: usize, const MORPH: bool>(
    voice: &mut UnisonVoice,
    step: u32,
    frames: &Between,
    morph: Ramp,
    shifts: &[u32; N],
    len: usize,
    out: &mut [[f32; N]; 2],
) {
    let len = len.min(N);
    let per_sample = 1.0 / len.max(1) as f32;
    // The value of a ramp in neighbouring samples, and the step to the next ones.
    let lanes = |from: f32, to: f32| {
        let step = (to - from) * per_sample;
        let values: [f32; LANES] = std::array::from_fn(|i| from + step * i as f32);
        (values, step * LANES as f32)
    };
    let (mut morphs, morph_step) = lanes(morph.from, morph.to);
    let (mut gains_left, step_left) = lanes(voice.from[0], voice.to[0]);
    let (mut gains_right, step_right) = lanes(voice.from[1], voice.to[1]);
    let mut phases: [u32; LANES] =
        std::array::from_fn(|i| voice.phase.wrapping_add(step.wrapping_mul(i as u32)));
    let far = step.wrapping_mul(LANES as u32);
    let [left, right] = out;
    let left = left[..len].chunks_mut(LANES);
    let right = right[..len].chunks_mut(LANES);
    for ((l, r), shifts) in left.zip(right).zip(shifts.chunks(LANES)) {
        let mut at = phases;
        at.iter_mut()
            .zip(shifts)
            .for_each(|(at, shift)| *at = at.wrapping_add(*shift));
        let s = frames.read::<MORPH>(at, morphs);
        if let (Ok(l), Ok(r)) = (
            <&mut [f32; LANES]>::try_from(&mut *l),
            <&mut [f32; LANES]>::try_from(&mut *r),
        ) {
            for i in 0..LANES {
                l[i] += s[i] * gains_left[i];
                r[i] += s[i] * gains_right[i];
            }
        } else {
            for (i, (l, r)) in l.iter_mut().zip(r).enumerate() {
                *l += s[i] * gains_left[i];
                *r += s[i] * gains_right[i];
            }
        }
        for i in 0..LANES {
            phases[i] = phases[i].wrapping_add(far);
            morphs[i] += morph_step;
            gains_left[i] += step_left;
            gains_right[i] += step_right;
        }
    }
    *voice.phase = voice.phase.wrapping_add(step.wrapping_mul(len as u32));
}

/// Adds one voice. `read` gets the phase, the frame number and the number of the sample.
#[inline]
fn add_voice(
    voice: &mut UnisonVoice,
    pitch: f32,
    frame: Ramp,
    read: impl Fn(u32, f32, usize) -> f32,
    len: usize,
    out: &mut StereoBlock,
) {
    let per_sample = 1.0 / len.max(1) as f32;
    let step = (pitch * 4_294_967_296.0) as u32;
    let frame_step = (frame.to - frame.from) * per_sample;
    let mut frame = frame.from;
    let [mut gain_left, mut gain_right] = voice.from;
    let step_left = (voice.to[0] - voice.from[0]) * per_sample;
    let step_right = (voice.to[1] - voice.from[1]) * per_sample;
    let mut phase = *voice.phase;
    let [left, right] = out;
    for (i, (l, r)) in left.iter_mut().zip(right.iter_mut()).take(len).enumerate() {
        let s = read(phase, frame, i);
        *l += s * gain_left;
        *r += s * gain_right;
        phase = phase.wrapping_add(step);
        frame += frame_step;
        gain_left += step_left;
        gain_right += step_right;
    }
    *voice.phase = phase;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings() -> OscillatorSettings {
        OscillatorSettings {
            detune_cents: 20.0,
            blend: 1.0,
            width: 1.0,
            ..OscillatorSettings::plain(0)
        }
    }

    fn block(s: OscillatorSettings) -> OscillatorBlock {
        OscillatorControl::default().next_block(&s, Source::table(0), Ramp::default(), 1.0)
    }

    fn power(b: &OscillatorBlock) -> f32 {
        b.gains.iter().flatten().map(|g| g * g).sum()
    }

    #[test]
    fn unison_keeps_the_loudness() {
        for unison in 1..=MAX_UNISON {
            for blend in [0.0, 0.4, 1.0] {
                let p = power(&block(OscillatorSettings {
                    unison,
                    blend,
                    ..settings()
                }));
                assert!(
                    (p - 1.0).abs() < 1.0e-4,
                    "{unison} voices, blend {blend}: {p}"
                );
            }
        }
    }

    #[test]
    fn detune_spreads_the_voices_evenly_around_the_note() {
        let b = block(OscillatorSettings {
            unison: 3,
            ..settings()
        });
        let cents = b.ratios.map(|r| 1200.0 * r.log2());
        assert!((cents[0] + 20.0).abs() < 0.01);
        assert!(cents[1].abs() < 0.01);
        assert!((cents[2] - 20.0).abs() < 0.01);
    }

    #[test]
    fn voices_not_in_use_stay_inside_the_detune() {
        let b = block(OscillatorSettings {
            unison: 2,
            ..settings()
        });
        assert!(b.ratios.iter().all(|r| 1200.0 * r.log2() < 20.01));
    }

    #[test]
    fn width_zero_is_mono_and_panning_moves_everything() {
        let mono = block(OscillatorSettings {
            unison: 7,
            width: 0.0,
            ..settings()
        });
        assert!(mono.gains.iter().all(|[l, r]| (l - r).abs() < 1.0e-6));
        let left = block(OscillatorSettings {
            unison: 7,
            pan: -1.0,
            ..settings()
        });
        assert!(left.gains.iter().all(|[_, r]| r.abs() < 1.0e-6));
    }

    #[test]
    fn a_stereo_unison_is_equally_loud_on_both_sides() {
        for unison in 2..=MAX_UNISON {
            let b = block(OscillatorSettings {
                unison,
                ..settings()
            });
            let side = |i: usize| b.gains.iter().map(|g| g[i] * g[i]).sum::<f32>();
            assert!(
                (side(0) - side(1)).abs() < 1.0e-4,
                "{unison}: {} {}",
                side(0),
                side(1)
            );
        }
    }

    #[test]
    fn transposition_adds_up() {
        let b = block(OscillatorSettings {
            octave: -1,
            semitones: 7,
            fine_cents: 50.0,
            ..settings()
        });
        assert!((1200.0 * b.ratios[0].log2() + 450.0).abs() < 0.01);
    }

    /// Two voices beside the centre come in right after the pitch jumped up, as when a note
    /// takes over the slot of a much lower one.
    #[test]
    fn unison_voices_that_come_in_do_not_use_the_levels_of_others() {
        let tables = Tables::new(crate::factory_library());
        let warped = std::array::from_fn(|_| WarpedCycle::new());
        let halfband = Halfband::new();
        let waves = Waves {
            tables: &tables,
            warped: &warped,
            halfband: &halfband,
            sample_rate: 48_000.0,
        };
        let with = |blend| {
            block(OscillatorSettings {
                unison: 3,
                blend,
                ..settings()
            })
        };
        let (narrow, wide) = (with(0.0), with(1.0));
        let render = |o: &mut Oscillator, block: &OscillatorBlock, note: f32| {
            let mut out = [[0.0; CONTROL_BLOCK]; 2];
            o.render(
                block,
                block,
                &waves,
                note,
                1.0,
                None,
                CONTROL_BLOCK,
                &mut out,
            );
        };
        let (low, high) = (0.001, 0.016);
        let table = waves.get(Source::table(0).wave).unwrap();
        let mut o = Oscillator::default();
        o.start(&narrow, low, 1.0, || 0, None);
        render(&mut o, &narrow, low);
        let centre_only = [None, Some(table.level(low)), None];
        assert_eq!(o.levels[..3], centre_only, "the centre voice has its own");
        render(&mut o, &narrow, high);
        render(&mut o, &wide, high);
        let own = |ratio| Some(table.level(high * ratio));
        let ratios = &wide.ratios;
        assert_eq!(
            o.levels[..3],
            [own(ratios[0]), own(ratios[1]), own(ratios[2])]
        );
        // Voices that went silent forget theirs.
        render(&mut o, &narrow, high);
        render(&mut o, &narrow, high);
        assert_eq!(o.levels[..3], [None, own(ratios[1]), None]);
    }

    #[test]
    fn samples_added_together_are_the_same_as_one_by_one() {
        let frame = |n: usize| (0..100).map(|k| (0.3 / (k + n) as f32, 0.1)).collect();
        let table = Wavetable::from_spectra("t", &[frame(1), frame(5), frame(9)]);
        let view = table.view_level(0);
        for (from, to) in [(1.0, 1.0), (0.2, 0.9)] {
            for len in 1..=CONTROL_BLOCK {
                let play = |together: bool| {
                    let (mut phase, mut out) = (0xF000_0000, [[0.1; CONTROL_BLOCK]; 2]);
                    let mut voice = UnisonVoice {
                        phase: &mut phase,
                        ratio: 1.0,
                        from: [0.0, 1.0],
                        to: [1.0, 0.5],
                    };
                    let (voice, out_now) = (&mut voice, &mut out);
                    if together {
                        let frames = view.between(from, to).unwrap();
                        let morph = Ramp {
                            from: from - frames.frame,
                            to: to - frames.frame,
                        };
                        let step = (0.013_f32 * 4_294_967_296.0) as u32;
                        let shifts = [0; CONTROL_BLOCK];
                        add_together(voice, step, &frames, morph, &shifts, len, out_now);
                    } else {
                        let read = |phase, frame, _| view.read(phase, frame);
                        add_voice(voice, 0.013, Ramp { from, to }, read, len, out_now);
                    }
                    (phase, out)
                };
                let ((phase, sound), (wanted_phase, wanted)) = (play(true), play(false));
                assert_eq!(phase, wanted_phase);
                for (a, b) in sound.iter().flatten().zip(wanted.iter().flatten()) {
                    assert!((a - b).abs() < 1.0e-4, "{len} samples: {a} instead of {b}");
                }
            }
        }
    }

    #[test]
    fn a_pitch_that_needs_another_mip_level_does_not_click() {
        // One full harmonic more or less in a level makes the largest difference.
        let table = Wavetable::from_spectra("t", &[vec![(1.0, 0.0); 1024]]);
        let (slow, fast) = (0.0110, 0.0112);
        assert_ne!(table.level(slow), table.level(fast));
        for start in (0..64).map(|i| i << 26) {
            let mut phase = start;
            let mut level = None;
            let mut play = |phase: &mut u32, pitch: f32| {
                let mut out = [[0.0; CONTROL_BLOCK]; 2];
                let voice = UnisonVoice {
                    phase,
                    ratio: 1.0,
                    from: [1.0; 2],
                    to: [1.0; 2],
                };
                let voices = std::iter::once((voice, &mut level));
                let ramp = Ramp::default();
                render_plain(&table, ramp, voices, pitch, CONTROL_BLOCK, &mut out);
                out[0]
            };
            play(&mut phase, slow);
            let at_change = phase;
            let first = play(&mut phase, fast)[0];
            let without_change = table.view_level(table.level(slow)).read(at_change, 0.0);
            assert!((first - without_change).abs() < 1.0e-6, "{start:x}");
        }
    }
}
