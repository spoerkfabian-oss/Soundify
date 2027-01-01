//! Modulation as it is heard: from the matrix to the samples.

use std::sync::Arc;

use soundify_dsp::{LfoPoint, LfoShape, ModSource, Transport, MAX_ROUTES};
use soundify_model::{
    Assignment, Instrument, MidiMessage, OscParam, Oscillator, ParamId, SharedState,
};

const RATE: f32 = 48_000.0;
const BLOCK: usize = 240;
const LEVEL: ParamId = ParamId::osc(Oscillator::A, OscParam::Level);
const UNISON: ParamId = ParamId::osc(Oscillator::A, OscParam::Unison);
const POSITION: ParamId = ParamId::osc(Oscillator::A, OscParam::Position);

/// An instrument with some knobs turned.
struct Setup {
    instrument: Instrument,
    shared: Arc<SharedState>,
    knobs: Vec<(ParamId, f32)>,
    transport: Option<Transport>,
}

impl Setup {
    /// A single sine at full sustain.
    fn new(assignments: &[Assignment]) -> Self {
        let shared = Arc::new(SharedState::default());
        shared.matrix().edit(|all| all.extend(assignments));
        Self {
            instrument: Instrument::new(RATE, shared.clone()),
            shared,
            knobs: vec![(UNISON, 0.0), (POSITION, 0.0), (ParamId::AMP_SUSTAIN, 1.0)],
            transport: None,
        }
    }

    /// Later settings win.
    fn turn(&mut self, id: ParamId, position: f32) {
        self.knobs.insert(0, (id, position));
    }

    fn play(&mut self, blocks: usize) -> Vec<f32> {
        let mut out = Vec::new();
        for _ in 0..blocks {
            let knobs = &self.knobs;
            let position = |id: ParamId| {
                let turned = knobs.iter().find(|(k, _)| *k == id);
                turned.map_or(id.spec().default, |(_, p)| *p)
            };
            self.instrument.begin_block(position, self.transport, true);
            let (mut l, mut r) = ([0.0; BLOCK], [0.0; BLOCK]);
            self.instrument.process(&mut l, &mut r);
            out.extend(l);
        }
        out
    }
}

fn peak(samples: &[f32]) -> f32 {
    samples.iter().fold(0.0, |p, s| p.max(s.abs()))
}

fn assign(source: ModSource, target: ParamId, depth: f32) -> Assignment {
    Assignment {
        depth,
        bipolar: false,
        ..Assignment::new(source, target)
    }
}

#[test]
fn an_lfo_moves_the_level_at_its_speed() {
    let mut s = Setup::new(&[assign(ModSource::Lfo(0), LEVEL, 1.0)]);
    s.turn(LEVEL, 0.0);
    s.shared.matrix().set_shape(0, LfoShape::ready_made(3));
    // Quarter notes at 120 bpm: twice per second, from loud to silent.
    s.instrument.note_on(69, 1.0);
    let out = s.play(200);
    let loudness: Vec<f32> = out.chunks(2_400).map(peak).collect();
    for round in loudness.chunks(10) {
        assert!(round[0] > 0.2, "{round:?}");
        assert!(round.windows(2).all(|w| w[1] < w[0]), "{round:?}");
        assert!(round[9] < 0.02, "{round:?}");
    }
    assert!(s.shared.lfo_phase(0).is_some());
    assert!(s.shared.modulated_position(LEVEL).is_some());
    s.shared.set_tempo(240.0);
    let faster: Vec<f32> = s.play(100).chunks(2_400).map(peak).collect();
    assert!(faster[5] > 3.0 * faster[4], "{faster:?}");
}

#[test]
fn every_note_has_its_own_modulation() {
    let mut s = Setup::new(&[assign(ModSource::Velocity, LEVEL, 1.0)]);
    s.turn(LEVEL, 0.0);
    s.instrument.note_on(69, 0.0);
    assert_eq!(peak(&s.play(20)), 0.0);
    s.instrument.note_on(81, 1.0);
    let both = s.play(20);
    assert!(peak(&both) > 0.2);
    // The loud note goes, the silent one stays silent.
    s.instrument.note_off(81);
    s.play(300);
    assert_eq!(s.shared.voices(), 1);
    assert_eq!(peak(&s.play(20)), 0.0);
}

#[test]
fn an_envelope_opens_the_filter_and_starts_again_with_every_note() {
    let mut s = Setup::new(&[assign(ModSource::Envelope(1), ParamId::FILTER_CUTOFF, 0.7)]);
    s.turn(ParamId::FILTER_ENABLED, 1.0);
    s.turn(ParamId::FILTER_CUTOFF, 0.0);
    for _ in 0..3 {
        s.instrument.note_on(69, 1.0);
        let out = s.play(200);
        assert!(peak(&out[..9_600]) > 0.1);
        assert!(peak(&out[43_200..]) < 0.01);
        s.instrument.note_off(69);
        s.play(20);
    }
}

#[test]
fn a_slow_envelope_starts_at_zero_after_silence() {
    let mut s = Setup::new(&[assign(ModSource::Envelope(1), LEVEL, 1.0)]);
    let [attack, _, sustain, release] = ParamId::envelope(1);
    for (id, value) in [(LEVEL, 0.0), (attack, 0.6), (sustain, 1.0), (release, 0.7)] {
        s.turn(id, value);
    }
    s.turn(ParamId::AMP_RELEASE, 0.0);
    let mut starts = Vec::new();
    for _ in 0..3 {
        s.instrument.note_on(69, 1.0);
        s.play(1);
        starts.push(s.shared.modulated_position(LEVEL).unwrap());
        s.play(200);
        assert!(s.shared.modulated_position(LEVEL).unwrap() > 0.2);
        s.instrument.note_off(69);
        s.play(100);
        assert_eq!(s.shared.voices(), 0);
    }
    assert!(starts.iter().all(|p| *p < 0.02), "{starts:?}");
}

#[test]
fn modulation_without_depth_changes_nothing_at_all() {
    // Turns every part of a note over to its own controls.
    let targets: Vec<ParamId> = ParamId::all().filter(|t| t.part().is_some()).collect();
    let still: Vec<Assignment> = targets
        .iter()
        .map(|t| assign(ModSource::Lfo(1), *t, 0.0))
        .collect();
    for some in still.chunks(MAX_ROUTES) {
        let play = |assignments: &[Assignment]| {
            let mut s = Setup::new(assignments);
            s.turn(ParamId::FILTER_ENABLED, 1.0);
            s.turn(ParamId::SUB_ENABLED, 1.0);
            s.turn(ParamId::NOISE_ENABLED, 1.0);
            s.turn(UNISON, 0.4);
            s.instrument.note_on(50, 0.8);
            let mut out = s.play(10);
            for id in &targets {
                s.turn(*id, 0.6);
            }
            out.extend(s.play(30));
            out
        };
        assert_eq!(play(some), play(&[]));
    }
}

#[test]
fn jumps_and_new_assignments_do_not_click() {
    let largest_step = |out: &[f32]| {
        out.windows(2)
            .fold(0.0_f32, |p, w| p.max((w[1] - w[0]).abs()))
    };
    for target in [
        LEVEL,
        ParamId::osc(Oscillator::A, OscParam::Pan),
        ParamId::MASTER,
    ] {
        let mut s = Setup::new(&[]);
        s.turn(LEVEL, 0.5);
        s.shared.matrix().set_shape(0, LfoShape::ready_made(4));
        s.instrument.note_on(45, 1.0);
        s.play(40);
        let mut out = Vec::new();
        for _ in 0..4 {
            s.shared
                .matrix()
                .edit(|all| all.push(assign(ModSource::Lfo(0), target, 0.4)));
            out.extend(s.play(130));
            s.shared.matrix().edit(Vec::clear);
            out.extend(s.play(33));
        }
        // A sine of 110 Hz at the loudest place, and what a glide of 5 ms adds.
        let limit = peak(&out) * (0.0144 + 0.012);
        let step = largest_step(&out);
        assert!(step < limit, "{}: {step}, limit {limit}", target.spec().key);
    }
}

#[test]
fn a_free_lfo_follows_the_song_and_a_triggered_one_the_note() {
    let mut s = Setup::new(&[assign(ModSource::Lfo(0), LEVEL, 0.1)]);
    let phase_at = |s: &mut Setup, beat: f64| {
        s.transport = Some(Transport {
            tempo: 120.0,
            beat: Some(beat),
        });
        s.instrument.note_on(60, 1.0);
        s.play(1);
        s.shared.lfo_phase(0).unwrap()
    };
    let triggered = phase_at(&mut s, 7.5);
    assert!(triggered < 0.02, "{triggered}");
    s.turn(ParamId::lfo(0).mode, 0.0);
    for beat in [7.5, 100.25] {
        let free = phase_at(&mut s, beat);
        assert!((free - beat.fract() as f32).abs() < 0.02, "{beat}: {free}");
    }
}

#[test]
fn an_lfo_in_envelope_mode_runs_once() {
    let mut s = Setup::new(&[assign(ModSource::Lfo(0), LEVEL, 1.0)]);
    s.turn(LEVEL, 0.0);
    s.turn(ParamId::lfo(0).mode, 1.0);
    s.shared.matrix().set_shape(0, LfoShape::ready_made(3));
    s.instrument.note_on(69, 1.0);
    let out = s.play(400);
    assert!(peak(&out[..9_600]) > 0.1);
    assert_eq!(peak(&out[26_000..]), 0.0);
}

#[test]
fn an_effect_stays_modulated_until_it_has_faded_away() {
    let find = |key: &str| ParamId::all().find(|id| id.spec().key == key).unwrap();
    let mix = find("fx_reverb_mix");
    // Everything the reverb adds comes from the assignment.
    let tail = |source: ModSource| {
        let mut s = Setup::new(&[assign(source, mix, 1.0)]);
        s.turn(find("fx_reverb_enabled"), 1.0);
        s.turn(mix, 0.0);
        s.turn(ParamId::macro_knob(0), 1.0);
        s.turn(ParamId::AMP_RELEASE, 0.0);
        s.instrument.note_on(69, 1.0);
        s.play(100);
        s.instrument.note_off(69);
        s.play(20);
        peak(&s.play(40))
    };
    let (velocity, macro_knob) = (tail(ModSource::Velocity), tail(ModSource::Macro(0)));
    assert!(velocity > 0.005, "{velocity}");
    assert!((macro_knob / velocity - 1.0).abs() < 0.05, "{macro_knob}");
    // The volume envelope is over, and so is what it moves.
    assert!(tail(ModSource::Envelope(0)) < 1.0e-4);
}

#[test]
fn random_lfos_move_every_note_in_its_own_way() {
    for kind in 1..4 {
        let mut s = Setup::new(&[assign(ModSource::Lfo(9), LEVEL, 1.0)]);
        let kind_id = ParamId::lfo(9).kind;
        s.turn(kind_id, kind_id.spec().curve.position(kind as f32));
        s.turn(LEVEL, 0.0);
        let ways: Vec<Vec<f32>> = (0..2)
            .map(|_| {
                s.instrument.note_on(69, 1.0);
                let look = |s: &mut Setup| {
                    s.play(20);
                    s.shared.lfo_value(9).unwrap()
                };
                let way = (0..60).map(|_| look(&mut s)).collect();
                s.instrument.release_all();
                s.play(300);
                way
            })
            .collect();
        let most = |way: &[f32]| way.iter().fold(0.0_f32, |p, v| p.max(*v));
        let least = |way: &[f32]| way.iter().fold(1.0_f32, |p, v| p.min(*v));
        for way in &ways {
            assert!(most(way) - least(way) > 0.4, "{kind}: {way:?}");
        }
        assert_ne!(ways[0], ways[1], "{kind}");
    }
}

#[test]
fn an_lfo_waits_and_rises() {
    let mut s = Setup::new(&[assign(ModSource::Lfo(4), LEVEL, 0.5)]);
    s.shared.matrix().set_shape(
        4,
        LfoShape::new(
            &[LfoPoint {
                y: 1.0,
                ..LfoPoint::default()
            }; 2],
        ),
    );
    let p = ParamId::lfo(4);
    s.turn(LEVEL, 0.2);
    for id in [p.delay, p.rise] {
        s.turn(id, id.spec().curve.position(0.5));
    }
    s.instrument.note_on(69, 1.0);
    let mut at = |blocks: usize| {
        s.play(blocks);
        s.shared.modulated_position(LEVEL).unwrap()
    };
    // Blocks of 5 ms: before the end of the delay, half way up, and there.
    assert_eq!(at(90), 0.2);
    assert!((at(60) - 0.45).abs() < 0.01);
    assert!((at(60) - 0.7).abs() < 1.0e-3);
}

#[test]
fn smoothing_rounds_the_jumps_of_an_lfo() {
    let steepest = |smooth: f32| {
        let mut s = Setup::new(&[assign(ModSource::Lfo(0), LEVEL, 1.0)]);
        s.shared.matrix().set_shape(0, LfoShape::ready_made(4));
        s.turn(ParamId::lfo(0).smooth, smooth);
        s.instrument.note_on(69, 1.0);
        let mut values = Vec::new();
        for _ in 0..200 {
            s.play(1);
            values.push(s.shared.lfo_value(0).unwrap());
        }
        values
            .windows(2)
            .fold(0.0_f32, |p, w| p.max((w[1] - w[0]).abs()))
    };
    assert_eq!(steepest(0.0), 1.0);
    assert!(steepest(0.4) < 0.1);
}

#[test]
fn the_fourth_envelope_and_the_last_macro_move_knobs() {
    for (source, knob) in [
        (ModSource::Envelope(3), ParamId::envelope(3)[2]),
        (ModSource::Macro(7), ParamId::macro_knob(7)),
    ] {
        let mut s = Setup::new(&[assign(source, LEVEL, 0.5)]);
        s.turn(LEVEL, 0.1);
        s.turn(knob, 0.5);
        s.instrument.note_on(69, 1.0);
        s.play(400);
        let position = s.shared.modulated_position(LEVEL).unwrap();
        assert!((position - 0.35).abs() < 0.01, "{source:?}: {position}");
    }
}

#[test]
fn a_second_source_and_a_curve_decide_how_far_a_knob_moves() {
    let moved = |a: Assignment, wheel: f32, macro_1: f32| {
        let mut s = Setup::new(&[a]);
        s.turn(LEVEL, 0.2);
        s.turn(ParamId::macro_knob(0), macro_1);
        s.instrument.midi(MidiMessage::ModWheel(wheel));
        s.instrument.note_on(69, 1.0);
        s.play(2);
        s.shared.modulated_position(LEVEL).unwrap() - 0.2
    };
    let mut a = assign(ModSource::Macro(0), LEVEL, 0.5);
    a.via = Some(ModSource::Wheel);
    for (wheel, macro_1, way) in [(0.0, 1.0, 0.0), (0.5, 1.0, 0.25), (1.0, 0.5, 0.25)] {
        let now = moved(a, wheel, macro_1);
        assert!((now - way).abs() < 1.0e-4, "{wheel} {macro_1}: {now}");
    }
    a.via = None;
    a.curve = 1.0;
    let slow = moved(a, 0.0, 0.5);
    a.curve = -1.0;
    let fast = moved(a, 0.0, 0.5);
    assert!(slow < 0.1 && fast > 0.4, "{slow} {fast}");
    a.curve = 1.0;
    assert!((moved(a, 0.0, 1.0) - 0.5).abs() < 1.0e-4, "the end stays");
    a.bipolar = true;
    a.depth = 0.2;
    assert!(moved(a, 0.0, 0.5).abs() < 1.0e-4, "the middle stays");
}

#[test]
fn a_second_source_runs_even_if_it_moves_nothing_else() {
    let mut a = assign(ModSource::Macro(0), LEVEL, 0.5);
    a.via = Some(ModSource::Lfo(2));
    let mut s = Setup::new(&[a]);
    s.turn(LEVEL, 0.0);
    s.turn(ParamId::macro_knob(0), 1.0);
    s.instrument.note_on(69, 1.0);
    let loudness: Vec<f32> = s.play(100).chunks(2_400).map(peak).collect();
    let loudest = peak(&loudness);
    assert!(loudness.iter().any(|l| *l < 0.2 * loudest), "{loudness:?}");
}

#[test]
fn aftertouch_moves_all_notes_and_chance_every_note_differently() {
    let mut s = Setup::new(&[assign(ModSource::Pressure, LEVEL, 0.5)]);
    s.turn(LEVEL, 0.2);
    s.instrument.note_on(69, 1.0);
    let position = |s: &mut Setup| {
        s.play(2);
        s.shared.modulated_position(LEVEL).unwrap()
    };
    assert!((position(&mut s) - 0.2).abs() < 1.0e-4);
    s.instrument.midi(MidiMessage::Pressure(1.0));
    assert!((position(&mut s) - 0.7).abs() < 1.0e-4);

    let mut s = Setup::new(&[assign(ModSource::Random, LEVEL, 1.0)]);
    s.turn(LEVEL, 0.0);
    let mut seen = Vec::new();
    for note in 40..52 {
        s.instrument.note_on(note, 1.0);
        let first = position(&mut s);
        assert_eq!(position(&mut s), first, "a note keeps its value");
        seen.push(first);
    }
    let low = seen.iter().copied().fold(1.0, f32::min);
    assert!(low < 0.35 && peak(&seen) > 0.65, "{seen:?}");
}
