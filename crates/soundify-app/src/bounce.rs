//! Renders the current sound into memory: one held note, or one round of the sequencer's
//! pattern, each until it has faded away.

use soundify_dsp::{factory_library, ClipSettings, CLIP_COUNT};
use soundify_model::{
    ClipParams, Instrument, OscParam, Oscillator, ParamAccess, ParamId, SharedState,
};

/// Sample rate of the result.
pub const RATE: u32 = 48_000;
const BLOCK: usize = 32;
/// Own wavetables fade in at their first use; so many blocks later they are there.
const WARM_UP: usize = 300;
/// How long a note is held, in quarter notes.
const HELD_BEATS: f32 = 4.0;
/// Softer than this is silence (-80 dB), if it lasts.
const SILENCE: f32 = 1.0e-4;
/// Longer than the longest pause between two echoes.
const SILENT_SECONDS: f32 = 2.5;
/// Sounds that never end are cut so long after the last key.
const LONGEST_TAIL: f32 = 20.0;
/// How long those fade out.
const FADE_SECONDS: f32 = 1.0;
const VELOCITY: f32 = 0.8;

/// A sound as it was at one moment, so that it can be rendered while the user goes on.
pub struct Snapshot {
    /// In the order of [`ParamId::all`].
    positions: Vec<f32>,
    shared: SharedState,
}

/// Left and right in turn, and what to call it.
pub struct Bounce {
    pub name: String,
    pub samples: Vec<f32>,
}

impl Snapshot {
    /// Quick: tables and recordings are shared, not copied.
    pub fn new(params: &dyn ParamAccess, shared: &SharedState) -> Self {
        Self {
            positions: ParamId::all().map(|id| params.get(id)).collect(),
            shared: shared.copy_sound(),
        }
    }

    fn value(&self, id: ParamId) -> f32 {
        id.spec().curve.value(self.positions[id.index()])
    }

    /// The pattern that the sequencer plays, if it is on and has notes.
    fn pattern(&self, p: &ClipParams) -> Option<usize> {
        let which = (self.value(p.pattern) as usize).clamp(1, CLIP_COUNT) - 1;
        let on = self.value(p.enabled) >= 0.5 && self.shared.clips().has_notes(which);
        on.then_some(which)
    }

    /// The wavetable or recording of the first oscillator that is on.
    fn name(&self) -> String {
        let on = |o: &Oscillator| self.value(ParamId::osc(*o, OscParam::Enabled)) >= 0.5;
        let Some(oscillator) = Oscillator::ALL.into_iter().find(on) else {
            return "Sound".into();
        };
        let which = oscillator as usize;
        let patch = soundify_model::patch(|id| self.positions[id.index()]);
        let settings = &patch.oscillators[which];
        if settings.kind == 4 {
            let choice = self.shared.instruments().choice(which);
            return choice.map_or("Sound".into(), |c| c.name);
        }
        if settings.kind != 0 {
            let sample = self.shared.own_samples().get(which);
            return sample.map_or("Sound".into(), |s| s.name().to_owned());
        }
        if settings.own_table {
            if let Some(table) = self.shared.own_tables().get(which) {
                return table.name().to_owned();
            }
        }
        let library = factory_library();
        let table = soundify_dsp::FACTORY_NAMES.get(settings.table.min(library.len() - 1));
        table.map_or("Sound".into(), |n| (*n).to_owned())
    }

    /// Plays it. Takes a moment: not for the interface or the audio thread.
    pub fn render(mut self) -> Bounce {
        self.shared.instruments().wait();
        let p = ParamId::sequencer();
        let pattern = self.pattern(&p);
        let key = self.shared.last_key();
        let by_itself = pattern.is_some() && self.value(p.start) >= 0.5;
        // Nothing may go on after the end.
        for id in [p.looping, p.hold, ParamId::arpeggiator().hold] {
            self.positions[id.index()] = 0.0;
        }
        let beats = match pattern {
            Some(which) => {
                let settings = ClipSettings {
                    speed: self.value(p.speed) as usize,
                    ..ClipSettings::default()
                };
                self.shared.clips().get(which).beats() as f32 / settings.factor() as f32
            }
            None => HELD_BEATS,
        };
        let key_name = [
            "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
        ];
        let key_name = key_name[usize::from(key % 12)];
        let octave = i32::from(key / 12) - 1;
        let sound = self.name();
        let name = match pattern {
            Some(which) => format!("{sound} pattern {}", which + 1),
            None => format!("{sound} {key_name}{octave}"),
        };

        let seconds = beats * 60.0 / self.shared.tempo().max(1.0);
        let blocks = |seconds: f32| (seconds * RATE as f32 / BLOCK as f32).round() as usize;
        let shared = std::sync::Arc::new(self.shared);
        let mut instrument = Instrument::new(RATE as f32, shared.clone());
        let mut samples = Vec::new();
        let held = blocks(seconds).max(1);
        let (mut silent, longest) = (0, held + blocks(LONGEST_TAIL));
        for i in 0..WARM_UP + longest {
            let (mut left, mut right) = ([0.0; BLOCK], [0.0; BLOCK]);
            let now = i.checked_sub(WARM_UP);
            shared.set_clip_runs(by_itself && now.is_some_and(|n| n < held));
            instrument.begin_block(|id| self.positions[id.index()], None, false);
            if !by_itself && now == Some(0) {
                instrument.note_on(key, VELOCITY);
            }
            if !by_itself && now == Some(held) {
                instrument.note_off(key);
            }
            instrument.process(&mut left, &mut right);
            let Some(now) = now else { continue };
            let both = || left.iter().zip(&right).flat_map(|(l, r)| [*l, *r]);
            samples.extend(both());
            silent = if now >= held && both().all(|x| x.abs() < SILENCE) {
                silent + 1
            } else {
                0
            };
            if now > held && silent >= blocks(SILENT_SECONDS) {
                break;
            }
        }
        if silent < blocks(SILENT_SECONDS) {
            let fade = (blocks(FADE_SECONDS) * BLOCK * 2).min(samples.len());
            let start = samples.len() - fade;
            for (i, x) in samples[start..].iter_mut().enumerate() {
                *x *= 1.0 - i as f32 / fade as f32;
            }
        }
        // A little silence stays, so that nothing ends hard.
        let spare = silent.saturating_sub(blocks(0.05)) * BLOCK * 2;
        // Whole bars for a pattern that ends with a rest.
        samples.truncate((samples.len() - spare).max(held * BLOCK * 2));
        Bounce { name, samples }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use soundify_dsp::{Clip, ClipNote};
    use soundify_model::ParamStore;
    use std::sync::Arc;

    fn seconds(b: &Bounce) -> f32 {
        b.samples.len() as f32 / 2.0 / RATE as f32
    }

    fn peak(samples: &[f32]) -> f32 {
        samples.iter().fold(0.0, |p, x| p.max(x.abs()))
    }

    #[test]
    fn one_note_is_held_and_fades_away() {
        let (params, shared) = (ParamStore::default(), SharedState::default());
        let b = Snapshot::new(&params, &shared).render();
        assert!(b.name.ends_with(" C4"), "{}", b.name);
        // Four beats at 120 per minute and a release of 0.25 s.
        assert!((2.05..3.0).contains(&seconds(&b)), "{}", seconds(&b));
        assert!(peak(&b.samples) > 0.05);
        assert!(peak(&b.samples[b.samples.len() - 200..]) < SILENCE);
    }

    #[test]
    fn echoes_after_a_pause_are_kept_and_endless_ones_fade_out() {
        let (params, shared) = (ParamStore::default(), SharedState::default());
        let set = |key: &str, value: f32| {
            let id = ParamId::all().find(|id| id.spec().key == key).unwrap();
            params.change(id, id.spec().curve.position(value));
        };
        set("amp_sustain", 0.0);
        set("amp_decay", 0.05);
        set("amp_release", 0.05);
        set("fx_delay_enabled", 1.0);
        set("fx_delay_sync", 0.0);
        set("fx_delay_time_left", 1.5);
        set("fx_delay_time_right", 1.5);
        set("fx_delay_mix", 0.5);
        set("fx_delay_feedback", 0.5);
        let b = Snapshot::new(&params, &shared).render();
        let at = |b: &Bounce, second: f32| {
            let i = (second * RATE as f32) as usize * 2;
            peak(&b.samples[i..i + 4_000])
        };
        assert!(at(&b, 3.01) > 0.01 && at(&b, 4.51) > 0.005);
        set("fx_delay_feedback", 1.0);
        let b = Snapshot::new(&params, &shared).render();
        assert!(peak(&b.samples[b.samples.len() - 20..]) < SILENCE);
    }

    #[test]
    fn the_pattern_is_played_once() {
        let (params, shared) = (ParamStore::default(), SharedState::default());
        let note = |start| ClipNote {
            start,
            length: 0.5,
            note: 60,
            velocity: 1.0,
            chance: 1.0,
        };
        shared
            .clips()
            .set(0, Arc::new(Clip::new(vec![note(0.0), note(6.0)], 8)));
        let p = ParamId::sequencer();
        params.change(p.enabled, 1.0);
        let at = |b: &Bounce, beat: f32| {
            let i = (beat * 0.5 * RATE as f32) as usize * 2;
            peak(b.samples.get(i..i + 2_000).unwrap_or(&[]))
        };
        for start in [0.0, 1.0] {
            params.change(p.start, start);
            let b = Snapshot::new(&params, &shared).render();
            assert!(b.name.ends_with(" pattern 1"), "{}", b.name);
            assert!(at(&b, 0.1) > 0.05 && at(&b, 6.1) > 0.05);
            assert!(at(&b, 4.0) < 0.01 && at(&b, 8.05) < 0.01, "only once");
            assert!((3.99..5.0).contains(&seconds(&b)), "{}", seconds(&b));
        }
    }
}
