//! The arpeggiator: plays held keys one after the other, in time with the song.

use crate::self_test::PhraseEvent;

/// Length of the step pattern at most.
pub const ARP_STEPS: usize = 16;
/// Names of the orders. Their order is part of saved sounds: never change it.
pub const ARP_MODES: [&str; 8] = [
    "Up", "Down", "Up Down", "Down Up", "Inward", "Played", "Random", "Chord",
];
/// Keys that take part at the same time; with more, the oldest is forgotten.
const MAX_KEYS: usize = 16;
/// A key this close to the next step (in steps) waits for it instead of playing at once.
const EARLY: f64 = 0.1;
/// The song may step back this far (in steps) without playing a step again.
const JITTER: f64 = 0.05;

/// Settings of the arpeggiator.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ArpSettings {
    /// Off means that keys play directly.
    pub enabled: bool,
    /// Order of the notes, see [`ARP_MODES`].
    pub mode: usize,
    /// Length of a step in quarter notes.
    pub beats: f32,
    /// The keys are repeated in so many octaves.
    pub octaves: usize,
    /// Length of the notes, as part of a step.
    pub gate: f32,
    /// Delay of every second step, from 0 to 1 (half a step).
    pub swing: f32,
    /// Keys go on after they are released, until new ones are pressed.
    pub hold: bool,
    /// Steps of the pattern before it starts again.
    pub steps: usize,
    /// Loudness of every step; 0 is a rest.
    pub levels: [f32; ARP_STEPS],
    /// Semitones added in every step.
    pub transpose: [f32; ARP_STEPS],
}

impl Default for ArpSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            mode: 0,
            beats: 0.25,
            octaves: 1,
            gate: 0.5,
            swing: 0.0,
            hold: false,
            steps: ARP_STEPS,
            levels: [1.0; ARP_STEPS],
            transpose: [0.0; ARP_STEPS],
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
struct Key {
    note: u8,
    velocity: f32,
    /// The finger is still on it.
    down: bool,
}

/// Holds the keys and plays them.
#[derive(Debug, Clone, Default)]
pub struct Arpeggiator {
    settings: ArpSettings,
    /// In the order they were pressed.
    keys: [Key; MAX_KEYS],
    count: usize,
    pedal: bool,
    /// Notes that sound.
    playing: [u8; MAX_KEYS],
    sounding: usize,
    /// Time in steps; whole numbers are the starts of steps without swing.
    position: f64,
    /// `position` follows a song.
    in_song: bool,
    /// Where the song should be now, in quarter notes.
    expected_beat: f64,
    /// The song went back, so even the same step has to be played again.
    jumped: bool,
    running: bool,
    /// The first step has to be played without waiting for its start.
    due: bool,
    /// The step that was played last.
    step: i64,
    /// End of the sounding notes.
    ends_at: f64,
    /// Steps since the first key.
    pattern: usize,
    /// Notes played since the first key.
    notes: usize,
    /// The note played last in random order.
    last: usize,
    random: u32,
}

impl Arpeggiator {
    /// Changes the settings. Returns true if it was switched on or off: then the caller must
    /// release the notes that sound.
    pub fn set(&mut self, settings: ArpSettings) -> bool {
        let switched = settings.enabled != self.settings.enabled;
        if self.settings.hold && !settings.hold && !self.pedal {
            self.forget_released();
        }
        self.settings = settings;
        if switched {
            // Only fingers count, whatever was held before.
            self.forget_released();
            self.sounding = 0;
            self.running = false;
            if settings.enabled && self.count > 0 {
                self.start();
            }
        }
        switched
    }

    /// True if keys go to the arpeggiator instead of the voices.
    pub fn is_on(&self) -> bool {
        self.settings.enabled
    }

    /// Place in the pattern that sounds right now.
    pub fn current_step(&self) -> Option<usize> {
        let steps = self.settings.steps.clamp(1, ARP_STEPS);
        (self.is_on() && self.running && !self.due).then(|| self.pattern.wrapping_sub(1) % steps)
    }

    /// Follows a song at `beat` quarter notes, or runs by itself.
    pub fn follow(&mut self, beat: Option<f64>) {
        let beat = beat.filter(|b| b.is_finite());
        let went_on = std::mem::replace(&mut self.in_song, beat.is_some());
        if let Some(beat) = beat {
            let step = f64::from(self.settings.beats.max(1.0e-3));
            let steps = beat / step;
            self.jumped |= went_on && beat < self.expected_beat - JITTER * step;
            self.position = steps.clamp(-1.0e12, 1.0e12);
        }
    }

    /// A key goes down.
    pub fn press(&mut self, note: u8, velocity: f32) {
        // After "hold", new keys replace the old ones.
        if !self.pedal && self.keys().iter().all(|k| !k.down) {
            self.count = 0;
        }
        self.forget(|k| k.note == note);
        if self.count == MAX_KEYS {
            // Rather one without a finger on it.
            let goes = self.keys().iter().position(|k| !k.down).unwrap_or(0);
            self.keys[goes..].rotate_left(1);
            self.count -= 1;
        }
        self.keys[self.count] = Key {
            note,
            velocity,
            down: true,
        };
        self.count += 1;
        if self.is_on() && !self.running {
            self.start();
        }
    }

    /// A key comes up.
    pub fn lift(&mut self, note: u8) {
        let count = self.count;
        for key in self.keys[..count].iter_mut().filter(|k| k.note == note) {
            key.down = false;
        }
        let held = self.settings.hold && self.is_on();
        if !held && !self.pedal {
            self.forget_released();
        }
    }

    /// A key is over, whatever the pedal does.
    pub fn cut_off(&mut self, note: u8) {
        self.forget(|k| k.note == note);
    }

    /// The sustain pedal keeps released keys.
    pub fn set_pedal(&mut self, down: bool) {
        self.pedal = down;
        if !down && !self.settings.hold {
            self.forget_released();
        }
    }

    /// Lets all keys and the pedal go. The caller must release the notes that sound.
    pub fn clear(&mut self) {
        self.count = 0;
        self.pedal = false;
        self.sounding = 0;
        self.running = false;
    }

    fn keys(&self) -> &[Key] {
        &self.keys[..self.count]
    }

    /// The notes of the keys, for example to release them.
    pub fn key_notes(&self) -> impl Iterator<Item = (u8, f32)> + '_ {
        self.keys().iter().map(|k| (k.note, k.velocity))
    }

    /// The notes that sound.
    pub fn sounding(&self) -> impl Iterator<Item = u8> + '_ {
        self.playing[..self.sounding].iter().copied()
    }

    fn forget(&mut self, goes: impl Fn(&Key) -> bool) {
        let mut kept = 0;
        for i in 0..self.count {
            if !goes(&self.keys[i]) {
                self.keys[kept] = self.keys[i];
                kept += 1;
            }
        }
        self.count = kept;
    }

    /// Forgets keys that only "hold" keeps.
    pub fn let_released_go(&mut self) {
        if !self.pedal {
            self.forget_released();
        }
    }

    fn forget_released(&mut self) {
        self.forget(|k| !k.down);
    }

    fn start(&mut self) {
        self.running = true;
        self.jumped = false;
        (self.pattern, self.notes) = (0, 0);
        self.last = usize::MAX;
        if !self.in_song {
            self.position = 0.0;
        }
        self.step = self.step_at(self.position);
        self.due = !self.in_song || self.start_of(self.step + 1) - self.position > EARLY;
    }

    /// Start of a step: every second one is late with swing.
    fn start_of(&self, step: i64) -> f64 {
        let late = f64::from(self.settings.swing.clamp(0.0, 1.0)) * 0.5;
        step as f64 + if step.rem_euclid(2) == 1 { late } else { 0.0 }
    }

    fn step_at(&self, position: f64) -> i64 {
        let step = position.floor() as i64;
        if self.start_of(step) > position {
            step - 1
        } else {
            step
        }
    }

    /// Plays what is due now. Returns how many samples (at most `available`, at least 1) to
    /// render before the next call.
    pub fn play(
        &mut self,
        available: usize,
        tempo: f32,
        sample_rate: f32,
        mut out: impl FnMut(PhraseEvent),
    ) -> usize {
        let beats = f64::from(tempo) / 60.0 / f64::from(sample_rate);
        // Positive, so that the time goes on.
        let per_sample = (beats / f64::from(self.settings.beats.max(1.0e-3))).max(1.0e-9);
        if self.count == 0 {
            self.running = false;
            self.due = false;
            self.silence(&mut out);
        }
        let mut len = available;
        if self.running {
            let now = self.step_at(self.position);
            let jumped = std::mem::take(&mut self.jumped);
            let back = now == self.step - 1 && self.start_of(self.step) - self.position < JITTER;
            if self.due || jumped || now != self.step && !back {
                self.step = now;
                self.silence(&mut out);
                let next = self.start_of(now + 1);
                // The first note can begin within a step; it keeps its length.
                let start = if self.due {
                    self.position
                } else {
                    self.start_of(now)
                };
                let length = next - self.start_of(now);
                let gate = f64::from(self.settings.gate.clamp(0.01, 1.0));
                self.ends_at = (start + gate * length).min(next);
                self.due = false;
                self.play_step(&mut out);
            } else if self.sounding > 0 && self.position >= self.ends_at {
                self.silence(&mut out);
            }
            let mut next = self.start_of(self.step + 1);
            if self.sounding > 0 {
                next = next.min(self.ends_at);
            }
            let samples = ((next - self.position) / per_sample).ceil();
            len = (samples.max(1.0) as usize).min(available);
        }
        self.position += per_sample * len as f64;
        self.expected_beat = self.position * f64::from(self.settings.beats.max(1.0e-3));
        len
    }

    fn silence(&mut self, out: &mut impl FnMut(PhraseEvent)) {
        self.sounding().for_each(|n| out(PhraseEvent::Release(n)));
        self.sounding = 0;
    }

    fn play_step(&mut self, out: &mut impl FnMut(PhraseEvent)) {
        let place = self.pattern % self.settings.steps.clamp(1, ARP_STEPS);
        self.pattern = self.pattern.wrapping_add(1);
        let level = self.settings.levels[place];
        if level.is_nan() || level <= 0.0 || self.count == 0 {
            return;
        }
        let octaves = self.settings.octaves.clamp(1, 4);
        let transpose = (self.settings.transpose[place] as i32).clamp(-48, 48);
        let chord = self.settings.mode == ARP_MODES.len() - 1;
        let mut sorted = self.keys;
        let sorted = &mut sorted[..self.count];
        if self.settings.mode != 5 {
            sorted.sort_unstable_by_key(|k| k.note);
        }
        let (first, last, octave) = if chord {
            (0, sorted.len(), self.notes % octaves)
        } else {
            let i = self.choose(sorted.len() * octaves);
            let key = i % sorted.len();
            (key, key + 1, i / sorted.len())
        };
        self.notes = self.notes.wrapping_add(1);
        for key in &sorted[first..last] {
            let note = in_range(i32::from(key.note) + 12 * octave as i32 + transpose);
            // Two keys can end up on the same note.
            if !self.sounding().any(|n| n == note) {
                self.playing[self.sounding] = note;
                self.sounding += 1;
                out(PhraseEvent::Press(note, key.velocity * level.min(1.0)));
            }
        }
    }

    /// The next of `total` notes (at least 1), counted from the lowest.
    fn choose(&mut self, total: usize) -> usize {
        let (i, last) = (self.notes % total, total - 1);
        // There and back, without playing the ends twice.
        let around = |i: usize| {
            let i = i % (2 * last).max(1);
            i.min(2 * last - i)
        };
        let i = match self.settings.mode {
            1 => last - i,
            2 => around(self.notes),
            3 => last - around(self.notes),
            4 if i % 2 == 0 => i / 2,
            4 => last - i / 2,
            6 => {
                // xorshift32; never the same note twice if there are others.
                let mut x = self.random.max(1);
                x ^= x << 13;
                x ^= x >> 17;
                x ^= x << 5;
                self.random = x;
                let others = if self.last < total { last } else { total };
                let i = x as usize % others.max(1);
                if self.last < total && i >= self.last {
                    (i + 1) % total
                } else {
                    i
                }
            }
            _ => i,
        };
        self.last = i;
        i
    }
}

/// Moves a note by octaves until it exists.
fn in_range(note: i32) -> u8 {
    let above = (note - 127).max(0);
    let below = (-note).max(0);
    let octaves = |n: i32| (n + 11) / 12;
    (note - 12 * octaves(above) + 12 * octaves(below)).clamp(0, 127) as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: f32 = 48_000.0;
    /// Samples of a sixteenth note at 120 quarter notes per minute.
    const STEP: usize = 6_000;

    fn arp(change: impl FnOnce(&mut ArpSettings)) -> Arpeggiator {
        let mut settings = ArpSettings {
            enabled: true,
            ..ArpSettings::default()
        };
        change(&mut settings);
        let mut arp = Arpeggiator::default();
        arp.set(settings);
        arp
    }

    /// Everything that happens: (sample, event).
    fn run(arp: &mut Arpeggiator, samples: usize) -> Vec<(usize, PhraseEvent)> {
        let (mut at, mut all) = (0, Vec::new());
        while at < samples {
            let available = (samples - at).min(32);
            at += arp.play(available, 120.0, RATE, |e| all.push((at, e)));
        }
        all
    }

    fn pressed(events: &[(usize, PhraseEvent)]) -> Vec<(usize, u8)> {
        let press = |(at, e): &(usize, PhraseEvent)| match e {
            PhraseEvent::Press(note, _) => Some((*at, *note)),
            PhraseEvent::Release(_) => None,
        };
        events.iter().filter_map(press).collect()
    }

    fn notes(arp: &mut Arpeggiator, count: usize) -> Vec<u8> {
        let events = pressed(&run(arp, count * STEP - 10));
        events.into_iter().map(|(_, note)| note).collect()
    }

    #[test]
    fn every_mode_has_its_order() {
        for (mode, octaves, wanted) in [
            (0, 1, [60, 64, 67, 60, 64, 67]),
            (0, 2, [60, 64, 67, 72, 76, 79]),
            (1, 1, [67, 64, 60, 67, 64, 60]),
            (2, 1, [60, 64, 67, 64, 60, 64]),
            (3, 1, [67, 64, 60, 64, 67, 64]),
            (4, 1, [60, 67, 64, 60, 67, 64]),
            (5, 1, [64, 60, 67, 64, 60, 67]),
        ] {
            let mut arp = arp(|s| (s.mode, s.octaves) = (mode, octaves));
            for note in [64, 60, 67] {
                arp.press(note, 1.0);
            }
            assert_eq!(notes(&mut arp, 6), wanted, "{}", ARP_MODES[mode]);
        }
        // One key works in every mode.
        for (mode, name) in ARP_MODES.iter().enumerate() {
            let mut arp = arp(|s| s.mode = mode);
            arp.press(50, 1.0);
            assert_eq!(notes(&mut arp, 4), [50; 4], "{name}");
        }
    }

    #[test]
    fn random_uses_all_notes_and_repeats_none_at_once() {
        let mut arp = arp(|s| s.mode = 6);
        for note in [60, 64, 67] {
            arp.press(note, 1.0);
        }
        let played = notes(&mut arp, 60);
        assert_eq!(played.len(), 60);
        assert!(played.windows(2).all(|w| w[0] != w[1]));
        assert!([60, 64, 67].iter().all(|n| played.contains(n)));
    }

    #[test]
    fn a_chord_plays_all_keys_at_once() {
        let mut arp = arp(|s| (s.mode, s.octaves) = (7, 2));
        arp.press(60, 1.0);
        arp.press(67, 1.0);
        let events = pressed(&run(&mut arp, 2 * STEP - 10));
        let wanted = [(0, 60), (0, 67), (STEP, 72), (STEP, 79)];
        assert_eq!(events.len(), 4);
        for ((at, note), wanted) in events.into_iter().zip(wanted) {
            assert!(at.abs_diff(wanted.0) <= 1 && note == wanted.1);
        }
    }

    #[test]
    fn time_gate_and_swing_are_exact() {
        let mut arp = arp(|s| (s.gate, s.swing) = (0.25, 0.5));
        arp.press(60, 1.0);
        let times: Vec<usize> = run(&mut arp, 4 * STEP - 10).iter().map(|e| e.0).collect();
        // The second step is late by a quarter of a step and shorter.
        let late = STEP / 4;
        let wanted = [
            0,
            (STEP + late) / 4,
            STEP + late,
            STEP + late + (STEP - late) / 4,
            2 * STEP,
            2 * STEP + (STEP + late) / 4,
            3 * STEP + late,
            3 * STEP + late + (STEP - late) / 4,
        ];
        assert_eq!(times.len(), wanted.len());
        for (time, wanted) in times.iter().zip(wanted) {
            assert!(time.abs_diff(wanted) <= 2, "{time} {wanted}");
        }
    }

    #[test]
    fn levels_rests_and_transposition_follow_the_pattern() {
        let mut arp = arp(|s| {
            s.steps = 3;
            s.levels[1] = 0.0;
            s.levels[2] = 0.5;
            s.transpose[2] = 7.0;
        });
        arp.press(60, 0.8);
        arp.press(62, 0.8);
        let events = run(&mut arp, 6 * STEP - 10);
        let played: Vec<_> = events
            .iter()
            .filter_map(|(_, e)| match e {
                PhraseEvent::Press(n, v) => Some((*n, *v)),
                PhraseEvent::Release(_) => None,
            })
            .collect();
        assert_eq!(played, [(60, 0.8), (69, 0.4), (60, 0.8), (69, 0.4)]);
    }

    #[test]
    fn it_follows_the_song_and_forgives_early_keys() {
        // At 120 BPM: a key shortly before beat 4 waits for it.
        let mut arp = arp(|_| {});
        arp.follow(Some(3.99));
        arp.press(60, 1.0);
        let first = pressed(&run(&mut arp, STEP))[0].0;
        assert!(first.abs_diff(240) <= 1, "{first}");
        // A late one plays at once, and the next one is in time again.
        arp.lift(60);
        run(&mut arp, 32);
        arp.follow(Some(4.05));
        arp.press(60, 1.0);
        let times = pressed(&run(&mut arp, STEP));
        assert_eq!(times[0].0, 0);
        assert!(times[1].0.abs_diff(4_800) <= 1, "{times:?}");
    }

    #[test]
    fn rounding_of_the_song_position_repeats_nothing() {
        let mut arp = arp(|_| {});
        arp.follow(Some(0.0));
        arp.press(60, 1.0);
        let mut count = 0;
        for block in 0..1_000 {
            let error = [1.0e-4, -1.0e-4][block % 2];
            arp.follow(Some(block as f64 * 0.01 + error));
            count += pressed(&run(&mut arp, 240)).len();
        }
        // Ten quarter notes; the last step begins at the end.
        assert!((40..=41).contains(&count), "{count}");
    }

    #[test]
    fn keys_end_with_the_fingers_unless_they_are_held() {
        let mut arp = arp(|_| {});
        arp.press(60, 1.0);
        run(&mut arp, 100);
        arp.lift(60);
        assert_eq!(run(&mut arp, 100), [(0, PhraseEvent::Release(60))]);
        assert_eq!(notes(&mut arp, 4), [0; 0]);

        for by_pedal in [true, false] {
            let hold = |hold| ArpSettings {
                enabled: true,
                hold,
                ..ArpSettings::default()
            };
            arp.set(hold(!by_pedal));
            arp.set_pedal(by_pedal);
            arp.press(60, 1.0);
            arp.lift(60);
            assert_eq!(notes(&mut arp, 2), [60, 60]);
            arp.press(62, 1.0);
            assert_eq!(arp.count, if by_pedal { 2 } else { 1 });
            arp.lift(62);
            arp.set(hold(false));
            arp.set_pedal(false);
            run(&mut arp, 32);
            assert_eq!(notes(&mut arp, 4), [0; 0]);
        }
    }

    #[test]
    fn nonsense_changes_nothing() {
        let mut arp = arp(|s| {
            (s.beats, s.gate, s.swing) = (f32::NAN, f32::NAN, f32::NAN);
            (s.mode, s.octaves, s.steps) = (99, 0, 0);
            s.levels = [f32::NAN; ARP_STEPS];
            s.transpose = [f32::INFINITY; ARP_STEPS];
        });
        for beat in [f64::NAN, f64::INFINITY, -1.0e300, 1.0e300] {
            arp.follow(Some(beat));
            (0..=127).for_each(|n| arp.press(n, 1.0));
            assert!(run(&mut arp, 5_000).len() < 5_000);
        }
        assert_eq!((in_range(-30), in_range(140), in_range(127)), (6, 116, 127));
    }
}
