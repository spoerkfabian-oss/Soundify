//! Modulation: envelopes, LFOs and other sources move the knobs, for every note on its own.
//!
//! The engine does not know the knobs. A [`Route`] carries the number of its target, and
//! [`Modulation::adjust`] writes a new knob position into the settings.

use crate::envelope::{bent, Envelope, EnvelopeRates, EnvelopeSettings};
use crate::lfo::{random, LfoRun, FREE_SEED};
use crate::patch::Patch;

/// Most assignments at the same time.
pub const MAX_ROUTES: usize = 64;
/// Number of envelopes besides the one for the volume.
pub const EXTRA_ENVELOPES: usize = 3;
/// Number of LFOs.
pub const LFO_COUNT: usize = 10;
/// Number of macro knobs.
pub const MACRO_COUNT: usize = 8;
/// Most points of an LFO shape.
pub const MAX_LFO_POINTS: usize = 24;
const SOURCES: usize = 1 + EXTRA_ENVELOPES + LFO_COUNT + 5 + MACRO_COUNT;

/// What moves a knob. All give values from 0 to 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ModSource {
    /// The volume envelope (0) or one of the others.
    Envelope(usize),
    /// An LFO.
    Lfo(usize),
    /// How hard the key was struck.
    Velocity,
    /// The key, from the lowest to the highest.
    Note,
    /// The mod wheel.
    Wheel,
    /// How hard the keys are pressed down after they were struck (aftertouch).
    Pressure,
    /// A value by chance that every note keeps.
    Random,
    /// A macro knob.
    Macro(usize),
}

impl ModSource {
    /// All sources in the order of menus.
    pub fn all() -> impl Iterator<Item = Self> + Clone {
        let envelopes = (0..=EXTRA_ENVELOPES).map(Self::Envelope);
        let lfos = (0..LFO_COUNT).map(Self::Lfo);
        let others = [
            Self::Velocity,
            Self::Note,
            Self::Wheel,
            Self::Pressure,
            Self::Random,
        ];
        let macros = (0..MACRO_COUNT).map(Self::Macro);
        envelopes.chain(lfos).chain(others).chain(macros)
    }

    fn index(self) -> usize {
        const LFOS: usize = 1 + EXTRA_ENVELOPES;
        const OTHERS: usize = LFOS + LFO_COUNT;
        match self {
            Self::Envelope(i) => i.min(EXTRA_ENVELOPES),
            Self::Lfo(i) => LFOS + i.min(LFO_COUNT - 1),
            Self::Velocity => OTHERS,
            Self::Note => OTHERS + 1,
            Self::Wheel => OTHERS + 2,
            Self::Pressure => OTHERS + 3,
            Self::Random => OTHERS + 4,
            Self::Macro(i) => OTHERS + 5 + i.min(MACRO_COUNT - 1),
        }
    }
}

/// The part of a note that a target belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    /// Oscillator A, B or C.
    Oscillator(usize),
    /// Sub oscillator.
    Sub,
    /// Noise source.
    Noise,
    /// One of the filters.
    Filter(usize),
    /// Volume envelope.
    Amp,
    /// What all notes share; it follows the newest note.
    Master,
    /// The effects; they follow the newest note too, also after its end.
    Effects,
}

/// One assignment of a source to a knob.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Route {
    /// What moves the knob.
    pub source: ModSource,
    /// A second source that decides how much of the way is gone.
    pub via: Option<ModSource>,
    /// Bends the way of the source, -1 to 1: above 0 it starts slowly, below 0 fast.
    pub curve: f32,
    /// Number of the knob for [`Modulation::adjust`].
    pub target: usize,
    /// What the knob belongs to.
    pub part: Part,
    /// Position of the knob itself, 0 to 1.
    pub position: f32,
    /// How far the knob moves at most, -1 to 1.
    pub depth: f32,
    /// Moves it to both sides instead of one.
    pub bipolar: bool,
}

/// How an LFO starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LfoMode {
    /// Runs all the time, the same for all notes.
    Free,
    /// Starts again with every note.
    #[default]
    Trigger,
    /// Starts with every note and stops at the end of its shape.
    Envelope,
}

/// Speed of an LFO.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum LfoRate {
    /// Rounds per second.
    Hertz(f32),
    /// Length of a round in quarter notes.
    Beats(f32),
}

/// A point of an LFO shape.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct LfoPoint {
    /// Time, 0 to 1.
    pub x: f32,
    /// Value, 0 to 1.
    pub y: f32,
    /// Curve of the way to the next point, -1 to 1; 0 is straight.
    pub bend: f32,
}

/// The shape of an LFO: points with straight or bent lines in between. The first lies at
/// time 0, the last at 1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LfoShape {
    points: [LfoPoint; MAX_LFO_POINTS],
    count: usize,
}

impl LfoShape {
    /// Puts points in order. Nonsense becomes 0, points beyond the maximum are left out.
    pub fn new(points: &[LfoPoint]) -> Self {
        let clean = |x: f32, low: f32| {
            if x.is_finite() {
                x.clamp(low, 1.0)
            } else {
                0.0
            }
        };
        let mut shape = Self {
            points: [LfoPoint::default(); MAX_LFO_POINTS],
            count: points.len().clamp(2, MAX_LFO_POINTS),
        };
        for (to, from) in shape.points.iter_mut().zip(points) {
            *to = LfoPoint {
                x: clean(from.x, 0.0),
                y: clean(from.y, 0.0),
                bend: clean(from.bend, -1.0),
            };
        }
        let used = &mut shape.points[..shape.count];
        // Stable, so points at the same time keep their order.
        used.sort_by(|a, b| a.x.total_cmp(&b.x));
        if let [first, .., last] = used {
            first.x = 0.0;
            last.x = 1.0;
        }
        shape
    }

    /// The points in order.
    pub fn points(&self) -> &[LfoPoint] {
        self.points.get(..self.count).unwrap_or(&[])
    }

    /// Value at a time from 0 to 1.
    pub fn value(&self, x: f32) -> f32 {
        let points = self.points();
        let next = points.partition_point(|p| p.x <= x);
        let last = points.last().map_or(0.0, |p| p.y);
        let (Some(from), Some(to)) = (points.get(next.wrapping_sub(1)), points.get(next)) else {
            return last;
        };
        let t = ((x - from.x) / (to.x - from.x).max(1.0e-9)).clamp(0.0, 1.0);
        from.y + (to.y - from.y) * bent(t, from.bend)
    }
}

/// Names of the ready-made LFO shapes.
pub const LFO_SHAPES: [&str; 5] = ["Sine", "Triangle", "Saw Up", "Saw Down", "Square"];

impl LfoShape {
    /// A ready-made shape by its place in [`LFO_SHAPES`]; the first for unknown ones.
    pub fn ready_made(index: usize) -> Self {
        // This bend comes within 2 % of a quarter of a sine.
        const ROUND: f32 = 0.27;
        let points: &[(f32, f32, f32)] = match index {
            1 => &[(0.0, 0.0, 0.0), (0.5, 1.0, 0.0), (1.0, 0.0, 0.0)],
            2 => &[(0.0, 0.0, 0.0), (1.0, 1.0, 0.0)],
            3 => &[(0.0, 1.0, 0.0), (1.0, 0.0, 0.0)],
            4 => &[
                (0.0, 1.0, 0.0),
                (0.5, 1.0, 0.0),
                (0.5, 0.0, 0.0),
                (1.0, 0.0, 0.0),
            ],
            _ => &[
                (0.0, 0.5, -ROUND),
                (0.25, 1.0, ROUND),
                (0.5, 0.5, -ROUND),
                (0.75, 0.0, ROUND),
                (1.0, 0.5, 0.0),
            ],
        };
        let mut all = [LfoPoint::default(); MAX_LFO_POINTS];
        for (to, (x, y, bend)) in all.iter_mut().zip(points) {
            *to = LfoPoint {
                x: *x,
                y: *y,
                bend: *bend,
            };
        }
        Self::new(all.get(..points.len()).unwrap_or(&[]))
    }
}

impl Default for LfoShape {
    fn default() -> Self {
        Self::ready_made(0)
    }
}

/// What an LFO gives.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LfoKind {
    /// Its drawn shape.
    #[default]
    Shape,
    /// A new random value every round.
    Random,
    /// Glides from one random value to the next.
    SmoothRandom,
    /// The Lorenz attractor: swings around two centres and never repeats.
    Chaos,
}

/// Names of the kinds. The order is part of saved sounds: never change it.
pub const LFO_KINDS: [&str; 4] = ["Shape", "Random", "Smooth Random", "Chaos"];

impl LfoKind {
    /// The kind by its place in [`LFO_KINDS`]; the first for unknown ones.
    pub fn from_index(index: usize) -> Self {
        match index {
            1 => Self::Random,
            2 => Self::SmoothRandom,
            3 => Self::Chaos,
            _ => Self::Shape,
        }
    }
}

/// Settings of one LFO.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LfoSettings {
    /// Speed.
    pub rate: LfoRate,
    /// How it starts.
    pub mode: LfoMode,
    /// What it gives.
    pub kind: LfoKind,
    /// Its shape, for [`LfoKind::Shape`].
    pub shape: LfoShape,
    /// Seconds after the key was pressed until it moves anything.
    pub delay: f32,
    /// Seconds from there until it moves as far as assigned.
    pub rise: f32,
    /// Rounds corners and jumps, 0 to 1.
    pub smooth: f32,
}

impl LfoSettings {
    /// How far it moves things, 0 to 1, some time after the key was pressed.
    fn strength(&self, seconds: f32) -> f32 {
        if seconds < self.delay {
            0.0
        } else if self.rise <= 0.0 {
            1.0
        } else {
            ((seconds - self.delay) / self.rise).min(1.0)
        }
    }

    /// Part of the way to a new value that is done after some time.
    fn smoothing(&self, seconds: f32) -> f32 {
        /// Seconds for most of the way at the strongest setting.
        const SLOWEST: f32 = 0.5;
        let time = SLOWEST * self.smooth * self.smooth;
        if time <= 1.0e-5 {
            1.0
        } else {
            1.0 - (-seconds / time).exp()
        }
    }
}

impl Default for LfoSettings {
    fn default() -> Self {
        Self {
            rate: LfoRate::Beats(1.0),
            mode: LfoMode::default(),
            kind: LfoKind::default(),
            shape: LfoShape::default(),
            delay: 0.0,
            rise: 0.0,
            smooth: 0.0,
        }
    }
}

/// All sources and assignments of a sound.
#[derive(Debug, Clone, Copy)]
pub struct Modulation {
    /// The envelopes besides the one for the volume.
    pub envelopes: [EnvelopeSettings; EXTRA_ENVELOPES],
    /// The LFOs.
    pub lfos: [LfoSettings; LFO_COUNT],
    /// Positions of the macro knobs, 0 to 1.
    pub macros: [f32; MACRO_COUNT],
    /// The active assignments. Those with the same target must stand together.
    pub routes: [Option<Route>; MAX_ROUTES],
    /// Writes a knob position (0 to 1) of a target into the settings.
    pub adjust: fn(&mut Patch, usize, f32),
}

impl Default for Modulation {
    /// Nothing is modulated.
    fn default() -> Self {
        let envelope = EnvelopeSettings {
            attack: 0.0,
            decay: 0.5,
            sustain: 0.0,
            release: 0.5,
            ..EnvelopeSettings::default()
        };
        Self {
            envelopes: [envelope; EXTRA_ENVELOPES],
            lfos: Default::default(),
            macros: [0.0; MACRO_COUNT],
            routes: [None; MAX_ROUTES],
            adjust: |_, _, _| {},
        }
    }
}

/// Values of all sources, and how strongly they move things.
struct Values {
    values: [f32; SOURCES],
    strengths: [f32; SOURCES],
}

impl Default for Values {
    fn default() -> Self {
        Self {
            values: [0.0; SOURCES],
            strengths: [1.0; SOURCES],
        }
    }
}

impl Values {
    fn set(&mut self, source: ModSource, value: f32) {
        self.values[source.index()] = value;
    }

    fn set_strength(&mut self, source: ModSource, strength: f32) {
        self.strengths[source.index()] = strength;
    }

    /// How far a route moves its knob.
    fn offset(&self, route: &Route) -> f32 {
        let source = route.source.index();
        let value = self.values[source];
        let way = if route.bipolar {
            // Both sides alike, so that the middle stays the middle.
            let way = 2.0 * value - 1.0;
            bent(way.abs().min(1.0), route.curve).copysign(way)
        } else {
            bent(value.clamp(0.0, 1.0), route.curve)
        };
        let via = route.via.map_or(1.0, |v| {
            let v = v.index();
            self.values[v] * self.strengths[v]
        });
        route.depth * self.strengths[source] * way * via
    }
}

/// A set of sources.
#[derive(Clone, Copy)]
struct Used(u32);

impl Used {
    fn contains(self, source: ModSource) -> bool {
        self.0 & 1 << source.index() != 0
    }
}
const _: () = assert!(SOURCES <= 32);

/// Knob positions with modulation, one per route.
pub type Positions = [f32; MAX_ROUTES];

impl Modulation {
    fn routes(&self) -> impl Iterator<Item = &Route> {
        self.routes.iter().flatten()
    }

    /// True if anything is assigned.
    pub fn is_used(&self) -> bool {
        self.routes().next().is_some()
    }

    /// True if a knob of this part is assigned.
    pub fn moves(&self, part: Part) -> bool {
        self.routes().any(|r| r.part == part)
    }

    fn used(&self) -> Used {
        let sources = self.routes().flat_map(|r| [Some(r.source), r.via]);
        Used(sources.flatten().fold(0, |used, s| used | 1 << s.index()))
    }

    /// Moves the knobs in `patch`. Returns where they stand.
    fn apply(&self, values: &Values, patch: &mut Patch) -> Positions {
        let mut positions = [0.0; MAX_ROUTES];
        let same =
            |a: &Option<Route>, b: &Option<Route>| a.map(|r| r.target) == b.map(|r| r.target);
        let mut start = 0;
        for group in self.routes.chunk_by(same) {
            let end = start + group.len();
            let mut routes = group.iter().flatten();
            if let Some(first) = routes.clone().next() {
                let offset: f32 = routes.by_ref().map(|r| values.offset(r)).sum();
                let position = (first.position + offset).clamp(0.0, 1.0);
                (self.adjust)(patch, first.target, position);
                if let Some(places) = positions.get_mut(start..end) {
                    places.fill(position);
                }
            }
            start = end;
        }
        positions
    }
}

/// Speed and place of the song, for LFOs that follow it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Transport {
    /// Quarter notes per minute.
    pub tempo: f32,
    /// Quarter notes since the beginning of the song, while it plays.
    pub beat: Option<f64>,
}

impl Default for Transport {
    fn default() -> Self {
        Self {
            tempo: 120.0,
            beat: None,
        }
    }
}

/// Length of a block in the units of LFOs.
#[derive(Debug, Clone, Copy)]
pub struct BlockTime {
    /// Samples.
    pub len: usize,
    /// Samples per second.
    pub sample_rate: f32,
    /// Quarter notes per minute.
    pub tempo: f32,
}

impl BlockTime {
    fn seconds(&self) -> f32 {
        self.len as f32 / self.sample_rate
    }

    fn rounds(&self, rate: LfoRate) -> f32 {
        let seconds = self.seconds();
        match rate {
            LfoRate::Hertz(hz) => hz * seconds,
            LfoRate::Beats(beats) => seconds * self.tempo / 60.0 / beats.max(1.0e-3),
        }
    }
}

/// The LFOs that run the same for all notes.
#[derive(Debug, Clone, Copy)]
pub struct FreeLfos([LfoRun; LFO_COUNT]);

impl Default for FreeLfos {
    /// Each with its own chaos.
    fn default() -> Self {
        Self(std::array::from_fn(|i| {
            LfoRun::new(random(FREE_SEED, i as u32, 0))
        }))
    }
}

impl FreeLfos {
    /// Puts the LFOs that follow the tempo where they belong in the song.
    pub fn follow_song(&mut self, modulation: &Modulation, beat: f64) {
        for (run, lfo) in self.0.iter_mut().zip(&modulation.lfos) {
            if let (LfoRate::Beats(beats), true) = (lfo.rate, beat.is_finite()) {
                run.go_to(beat / f64::from(beats.max(1.0e-3)));
            }
        }
    }

    /// Call once per block.
    pub fn advance(&mut self, modulation: &Modulation, time: &BlockTime) {
        for (run, lfo) in self.0.iter_mut().zip(&modulation.lfos) {
            run.advance(lfo, time.rounds(lfo.rate), false);
        }
    }
}

/// What the player moves besides the keys, 0 to 1.
#[derive(Debug, Clone, Copy, Default)]
pub struct Hands {
    /// The mod wheel.
    pub wheel: f32,
    /// Aftertouch.
    pub pressure: f32,
}

/// What does not come from the note's own envelopes and LFOs.
#[derive(Debug, Clone, Copy)]
pub struct NoteInput {
    /// Level of the volume envelope.
    pub amp: f32,
    /// 0 to 1.
    pub velocity: f32,
    /// MIDI note.
    pub note: u8,
    /// Mod wheel and aftertouch.
    pub hands: Hands,
}

/// Where the modulation of a note stands, for the interface.
#[derive(Debug, Clone, Copy)]
pub struct ModulationState {
    /// Knob positions with modulation, one per route.
    pub positions: Positions,
    /// Times in the LFO shapes, 0 to 1.
    pub lfo_phases: [f32; LFO_COUNT],
    /// What the LFOs give, 0 to 1; 0 for those that move nothing.
    pub lfo_values: [f32; LFO_COUNT],
}

/// The envelopes and LFOs of one note.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoteModulation {
    envelopes: [Envelope; EXTRA_ENVELOPES],
    lfos: [LfoRun; LFO_COUNT],
    /// Outputs of the LFOs behind [`LfoSettings::smooth`]; none before their first block.
    smoothed: [Option<f32>; LFO_COUNT],
    /// Seconds since the key was pressed.
    seconds: f32,
    /// Different for every note, for the random LFOs.
    seed: u32,
}

impl NoteModulation {
    /// A key was pressed. `seed` makes the random LFOs of this note different from others.
    pub fn press(&mut self, seed: u32) {
        self.envelopes.iter_mut().for_each(Envelope::press);
        self.seed = seed;
        self.seconds = 0.0;
        self.lfos = std::array::from_fn(|i| LfoRun::new(random(seed, i as u32, 0)));
    }

    /// The key was released.
    pub fn release(&mut self) {
        self.envelopes.iter_mut().for_each(Envelope::release);
    }

    /// Moves the knobs in `patch` to where they stand at the start of a block, then goes on
    /// to its end.
    pub fn advance(
        &mut self,
        modulation: &Modulation,
        free: &FreeLfos,
        input: &NoteInput,
        time: &BlockTime,
        patch: &mut Patch,
    ) -> ModulationState {
        let used = modulation.used();
        let mut values = Values::default();
        values.set(ModSource::Envelope(0), input.amp);
        values.set(ModSource::Velocity, input.velocity);
        values.set(ModSource::Note, f32::from(input.note.min(127)) / 127.0);
        values.set(ModSource::Wheel, input.hands.wheel);
        values.set(ModSource::Pressure, input.hands.pressure);
        // Like the LFOs, each with a number of its own.
        let chance = random(self.seed, LFO_COUNT as u32, 0);
        values.set(ModSource::Random, chance as f32 / u32::MAX as f32);
        for (i, position) in modulation.macros.iter().enumerate() {
            values.set(ModSource::Macro(i), *position);
        }
        let envelopes = self.envelopes.iter_mut().zip(&modulation.envelopes);
        for (i, (envelope, settings)) in envelopes.enumerate() {
            let source = ModSource::Envelope(i + 1);
            values.set(source, envelope.level());
            if used.contains(source) {
                let rates = EnvelopeRates::new(settings, time.sample_rate);
                for _ in 0..time.len {
                    envelope.next(&rates);
                }
            }
        }
        let seconds = time.seconds();
        let mut lfo_phases = [0.0; LFO_COUNT];
        let mut lfo_values = [0.0; LFO_COUNT];
        let own = self.lfos.iter_mut().zip(&mut self.smoothed);
        for (i, ((own, smoothed), lfo)) in own.zip(&modulation.lfos).enumerate() {
            let source = ModSource::Lfo(i);
            let (run, seed) = match lfo.mode {
                LfoMode::Free => (free.0[i], FREE_SEED),
                LfoMode::Trigger | LfoMode::Envelope => (*own, self.seed),
            };
            lfo_phases[i] = run.phase;
            if used.contains(source) {
                let target = run.value(lfo, random(seed, i as u32, 0));
                let value = match *smoothed {
                    Some(before) => before + (target - before) * lfo.smoothing(seconds),
                    None => target,
                };
                *smoothed = Some(value);
                lfo_values[i] = value;
                values.set(source, value);
                values.set_strength(source, lfo.strength(self.seconds));
            } else {
                *smoothed = None;
            }
            // The own one waits; a free one runs all the time.
            if self.seconds >= lfo.delay {
                let once = lfo.mode == LfoMode::Envelope;
                own.advance(lfo, time.rounds(lfo.rate), once);
            }
        }
        // More precise than needed for hours.
        self.seconds = (self.seconds + seconds).min(10_000.0);
        ModulationState {
            positions: modulation.apply(&values, patch),
            lfo_phases,
            lfo_values,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ready_made_shapes_run_as_named() {
        let at = |shape: usize, x: f32| LfoShape::ready_made(shape).value(x);
        for i in 0..100 {
            let x = i as f32 / 100.0;
            let sine = 0.5 + 0.5 * (x * std::f32::consts::TAU).sin();
            assert!((at(0, x) - sine).abs() < 0.02, "{x}: {}", at(0, x));
            assert!((at(2, x) - x).abs() < 1.0e-6);
            assert!((at(3, x) - 1.0 + x).abs() < 1.0e-6);
            assert_eq!(at(4, x), if x < 0.5 { 1.0 } else { 0.0 });
        }
        assert_eq!([at(1, 0.0), at(1, 0.5), at(1, 1.0)], [0.0, 1.0, 0.0]);
    }

    #[test]
    fn any_points_make_a_usable_shape() {
        let p = |x, y, bend| LfoPoint { x, y, bend };
        let many = vec![p(0.5, 0.5, 3.0); 100];
        let odd = [
            p(f32::NAN, 2.0, -9.0),
            p(-4.0, -1.0, f32::INFINITY),
            p(0.3, 0.3, 1.0),
        ];
        for points in [&[][..], &[p(0.7, 1.0, 0.0)], &odd, &many] {
            let shape = LfoShape::new(points);
            assert!(shape.points().len() >= 2);
            for x in [-1.0, 0.0, 0.3, 0.5, 0.999, 1.0, 2.0, f32::NAN] {
                assert!((0.0..=1.0).contains(&shape.value(x)), "{points:?} at {x}");
            }
        }
    }

    #[test]
    fn every_source_has_its_own_place() {
        let mut seen = [false; SOURCES];
        for source in ModSource::all() {
            assert!(!std::mem::replace(&mut seen[source.index()], true));
        }
        assert_eq!(seen, [true; SOURCES]);
    }
}
