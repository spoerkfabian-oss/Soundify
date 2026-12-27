//! The clip sequencer: plays a drawn pattern of notes, started by a key or by itself.

use std::sync::Arc;

use crate::self_test::PhraseEvent;

/// Patterns of a sound.
pub const CLIP_COUNT: usize = 12;
/// Most notes of a pattern.
pub const MAX_CLIP_NOTES: usize = 512;
/// Longest pattern in quarter notes.
pub const MAX_CLIP_BEATS: usize = 64;
/// Shortest note in quarter notes.
pub const MIN_NOTE_BEATS: f32 = 1.0 / 64.0;
/// Names of what starts a pattern. Their order is part of saved sounds: never change it.
pub const CLIP_STARTS: [&str; 2] = ["Key", "Song"];
/// Names of the speeds. Their order is part of saved sounds: never change it.
pub const CLIP_SPEEDS: [&str; 5] = ["1/4 x", "1/2 x", "1 x", "2 x", "4 x"];

/// Notes of a pattern that sound at the same time.
const MAX_SOUNDING: usize = 32;
/// Swing moves every second sixteenth.
const SWING_PAIR: f64 = 0.5;
/// The song may differ this far from what was expected (in quarter notes) without counting as a
/// jump.
const JITTER: f64 = 0.05;
/// So much of a note may have passed when the song starts (in quarter notes).
const SLIGHTLY_LATE: f64 = 0.01;
/// The same after a jump: a block that crosses the end of a loop hides its first notes. At most
/// this much, however long the blocks are.
const LATE_AFTER_JUMP: f64 = 0.1;

/// A note of a pattern; times in quarter notes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ClipNote {
    /// From the start of the pattern.
    pub start: f32,
    /// How long it is held.
    pub length: f32,
    /// MIDI note.
    pub note: u8,
    /// 0 to 1.
    pub velocity: f32,
    /// How often it plays: 1 always, 0 never.
    pub chance: f32,
}

/// A pattern of notes. Never changes; edit it by making a new one.
#[derive(Debug, Clone, PartialEq)]
pub struct Clip {
    /// Sorted by start, then by note.
    notes: Vec<ClipNote>,
    beats: usize,
}

impl Default for Clip {
    fn default() -> Self {
        Self::new(Vec::new(), 4)
    }
}

impl Clip {
    /// A pattern of `beats` quarter notes. Notes beyond its end, without sensible numbers or
    /// beyond [`MAX_CLIP_NOTES`] are dropped; the rest is brought into range.
    pub fn new(mut notes: Vec<ClipNote>, beats: usize) -> Self {
        let beats = beats.clamp(1, MAX_CLIP_BEATS);
        let end = beats as f32;
        notes.retain(|n| {
            let all = [n.start, n.length, n.velocity, n.chance];
            all.iter().all(|v| v.is_finite()) && n.start < end && n.note < 128
        });
        for n in &mut notes {
            n.start = n.start.max(0.0);
            n.length = n.length.clamp(MIN_NOTE_BEATS, end);
            n.velocity = n.velocity.clamp(0.0, 1.0);
            n.chance = n.chance.clamp(0.0, 1.0);
        }
        notes.sort_by(|a, b| a.start.total_cmp(&b.start).then(a.note.cmp(&b.note)));
        notes.truncate(MAX_CLIP_NOTES);
        Self { notes, beats }
    }

    /// Its notes, sorted by start.
    pub fn notes(&self) -> &[ClipNote] {
        &self.notes
    }

    /// Its length in quarter notes.
    pub fn beats(&self) -> usize {
        self.beats
    }

    fn contains(&self, wanted: &ClipNote) -> bool {
        let first = self.notes.partition_point(|n| n.start < wanted.start);
        let same_start = self.notes[first..]
            .iter()
            .take_while(|n| n.start == wanted.start);
        same_start.into_iter().any(|n| n.note == wanted.note)
    }
}

/// Settings of the sequencer.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ClipSettings {
    /// Off means that nothing is played and keys play directly.
    pub enabled: bool,
    /// It runs by itself, with the song or [`ClipSettings::running`], instead of by keys.
    pub by_itself: bool,
    /// Runs by itself also without a song.
    pub running: bool,
    /// Index into [`CLIP_SPEEDS`].
    pub speed: usize,
    /// Semitones added to every note.
    pub transpose: i32,
    /// Delay of every second sixteenth, 0 to 1 (half a sixteenth).
    pub swing: f32,
    /// It begins again at its end.
    pub looping: bool,
    /// It goes on after the key is released.
    pub hold: bool,
}

impl Default for ClipSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            by_itself: false,
            running: false,
            speed: 2,
            transpose: 0,
            swing: 0.0,
            looping: true,
            hold: false,
        }
    }
}

impl ClipSettings {
    /// How many times faster than drawn the pattern runs.
    pub fn factor(&self) -> f64 {
        const FACTORS: [f64; CLIP_SPEEDS.len()] = [0.25, 0.5, 1.0, 2.0, 4.0];
        FACTORS.get(self.speed).map_or(1.0, |f| *f)
    }

    /// Time with swing for a time in the pattern. Always growing, so the order of notes stays.
    fn swung(&self, straight: f64) -> f64 {
        let late = self.late();
        let pair = (straight / SWING_PAIR).floor() * SWING_PAIR;
        let (part, half) = (straight - pair, SWING_PAIR / 2.0);
        pair + if part < half {
            part * (half + late) / half
        } else {
            half + late + (part - half) * (half - late) / half
        }
    }

    /// The time in the pattern for a time with swing.
    fn straight(&self, swung: f64) -> f64 {
        let late = self.late();
        let pair = (swung / SWING_PAIR).floor() * SWING_PAIR;
        let (part, half) = (swung - pair, SWING_PAIR / 2.0);
        pair + if part < half + late {
            part * half / (half + late)
        } else {
            half + (part - half - late) * half / (half - late)
        }
    }

    fn late(&self) -> f64 {
        // Comparison instead of clamp: NaN becomes 0.
        let swing = if self.swing > 0.0 {
            self.swing.min(1.0)
        } else {
            0.0
        };
        f64::from(swing) * SWING_PAIR / 4.0
    }
}

#[derive(Debug, Clone, Copy)]
struct Sounding {
    /// As it is played, and as it stands in the pattern.
    note: u8,
    from: ClipNote,
    /// In pattern time.
    end: f64,
}

/// Plays the chosen pattern.
#[derive(Debug, Clone, Default)]
pub struct Sequencer {
    settings: ClipSettings,
    clip: Option<Arc<Clip>>,
    /// Keys that are down, as bits.
    keys: u128,
    pedal: bool,
    /// The key that was pressed last, and how hard.
    key: Option<(u8, f32)>,
    /// A key keeps the pattern going.
    held: bool,
    running: bool,
    /// Where the song is, in quarter notes.
    song: Option<f64>,
    /// Quarter notes since the start, with speed and swing.
    time: f64,
    /// Quarter notes rendered since the song told its position, and in the block before.
    since: f64,
    block: f64,
    /// Quarter notes per sample.
    per_sample: f64,
    /// Everything before this pattern time has been played.
    played: f64,
    sounding: [Option<Sounding>; MAX_SOUNDING],
    random: u32,
}

impl Sequencer {
    /// Changes the settings. Returns true if keys now go another way than before: then the
    /// caller must release everything that sounds.
    pub fn set(&mut self, settings: ClipSettings) -> bool {
        self.change(|s| s.settings = settings)
    }

    /// Chooses the pattern; it goes on at the same time in the new one. Returns the same as
    /// [`Sequencer::set`]. Somebody outside the audio thread must hold the pattern too, as long
    /// as this may.
    pub fn set_clip(&mut self, clip: &Option<Arc<Clip>>) -> bool {
        let same = match (&self.clip, clip) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        };
        !same && self.change(|s| s.clip.clone_from(clip))
    }

    fn change(&mut self, change: impl FnOnce(&mut Self)) -> bool {
        let took_keys = self.takes_keys();
        change(self);
        let switched = took_keys != self.takes_keys();
        if switched {
            self.clear();
        }
        self.update_held();
        switched
    }

    /// True if keys start the pattern instead of playing notes. Without any notes in the
    /// pattern they play as usual.
    pub fn takes_keys(&self) -> bool {
        self.settings.enabled && !self.settings.by_itself && self.has_notes()
    }

    fn has_notes(&self) -> bool {
        self.clip.as_ref().is_some_and(|c| !c.notes.is_empty())
    }

    /// True while the pattern plays.
    pub fn is_running(&self) -> bool {
        self.running
    }

    /// Place in the pattern in quarter notes, while it runs.
    pub fn place(&self) -> Option<f32> {
        let clip = self.clip.as_ref().filter(|_| self.running)?;
        let place = self.settings.straight(self.time);
        if !self.settings.looping && !(0.0..clip.beats as f64).contains(&place) {
            return None;
        }
        Some(place.rem_euclid(clip.beats as f64) as f32)
    }

    /// Tells where the song is, in quarter notes; nothing if there is none or it stands still.
    pub fn follow(&mut self, beat: Option<f64>) {
        self.block = std::mem::take(&mut self.since);
        self.song = beat
            .filter(|b| b.is_finite())
            .map(|b| b.clamp(-1.0e9, 1.0e9));
    }

    /// A key goes down. The first one starts the pattern, others change its pitch.
    pub fn press(&mut self, note: u8, velocity: f32) {
        if !self.held {
            self.start(0.0, 0.0);
            // What still sounds belongs to the time before.
            for s in self.sounding.iter_mut().flatten() {
                s.end = f64::NEG_INFINITY;
            }
        }
        self.keys |= 1 << note.min(127);
        self.key = Some((note.min(127), velocity));
        self.held = true;
        self.running = true;
    }

    /// A key comes up.
    pub fn lift(&mut self, note: u8) {
        self.keys &= !(1 << note.min(127));
        self.update_held();
    }

    /// The sustain pedal keeps the pattern going.
    pub fn set_pedal(&mut self, down: bool) {
        self.pedal = down;
        self.update_held();
    }

    fn update_held(&mut self) {
        self.held &= self.keys != 0 || self.pedal || self.settings.hold;
    }

    /// Lets all keys and the pedal go. The caller must release the notes that sound.
    pub fn clear(&mut self) {
        self.keys = 0;
        self.pedal = false;
        self.held = false;
        self.sounding = [None; MAX_SOUNDING];
    }

    fn start(&mut self, time: f64, early: f64) {
        self.time = time;
        self.played = self.settings.straight(time) - early;
        self.running = true;
    }

    /// Plays what is due now. Returns how many samples (at most `available`, at least 1) can
    /// be rendered before the next call. Then call [`Sequencer::advance`].
    pub fn play(
        &mut self,
        available: usize,
        tempo: f32,
        sample_rate: f32,
        mut out: impl FnMut(PhraseEvent),
    ) -> usize {
        let settings = self.settings;
        let factor = settings.factor();
        // Positive, so that the time goes on.
        self.per_sample = (f64::from(tempo) / 60.0 / f64::from(sample_rate)).max(1.0e-9);
        let song = self.song;
        let goes = settings.enabled
            && if settings.by_itself {
                song.is_some() || settings.running
            } else {
                self.held
            };
        if !goes {
            self.running = false;
        } else if settings.by_itself {
            let wanted = song.map(|b| b * factor);
            let jumped = wanted.is_some_and(|w| (w - self.time).abs() > JITTER * factor.max(1.0));
            if self.running && jumped && self.goes_on_at(wanted.unwrap_or(0.0)) {
                // The end of a loop: nothing is interrupted.
            } else if !self.running || jumped {
                let late = match wanted {
                    None => 0.0,
                    Some(_) if !self.running => SLIGHTLY_LATE,
                    Some(_) => (self.block * factor).clamp(SLIGHTLY_LATE, LATE_AFTER_JUMP),
                };
                self.end_notes(&mut out, |_| true);
                self.start(wanted.unwrap_or(0.0), late);
            } else if let Some(wanted) = wanted {
                self.time = wanted;
            }
        }
        if !self.running {
            self.end_notes(&mut out, |_| true);
            return available;
        }
        let Some(clip) = self.clip.take() else {
            self.end_notes(&mut out, |_| true);
            self.played = settings.straight(self.time);
            return available;
        };
        let now = settings.straight(self.time);
        self.end_notes(&mut out, |s| s.end <= now || !clip.contains(&s.from));
        self.start_notes(&clip, now, &mut out);
        self.played = self.played.max(now.next_up());
        let next = self.next_event(&clip);
        self.clip = Some(clip);
        let samples = (settings.swung(next) - self.time) / (self.per_sample * factor);
        // Out of range becomes the nearest number.
        (samples.ceil().max(1.0) as usize).min(available)
    }

    /// Moves to `time` if the pattern stands at the same place there, so that everything goes on.
    fn goes_on_at(&mut self, time: f64) -> bool {
        let Some(clip) = self.clip.as_ref().filter(|_| self.settings.looping) else {
            return false;
        };
        let beats = clip.beats as f64;
        let rounds = ((time - self.time) / beats).round();
        if (time - self.time - rounds * beats).abs() > SLIGHTLY_LATE {
            return false;
        }
        self.time = time;
        self.played += rounds * beats;
        for s in self.sounding.iter_mut().flatten() {
            s.end += rounds * beats;
        }
        true
    }

    /// So many samples have been rendered since [`Sequencer::play`].
    pub fn advance(&mut self, samples: usize) {
        let beats = self.per_sample * samples as f64;
        self.song = self.song.map(|b| b + beats);
        self.since += beats;
        self.time += beats * self.settings.factor();
    }

    fn end_notes(&mut self, out: &mut impl FnMut(PhraseEvent), ends: impl Fn(&Sounding) -> bool) {
        for place in &mut self.sounding {
            if let Some(s) = place.take_if(|s| ends(s)) {
                out(PhraseEvent::Release(s.note));
            }
        }
    }

    /// Plays all notes that begin from `played` to `now`.
    fn start_notes(&mut self, clip: &Clip, now: f64, out: &mut impl FnMut(PhraseEvent)) {
        let beats = clip.beats as f64;
        let first = (self.played / beats).floor();
        for round in [first, first + 1.0] {
            let begin = round * beats;
            if begin > now || !self.settings.looping && round != 0.0 {
                continue;
            }
            let from = clip
                .notes
                .partition_point(|n| begin + f64::from(n.start) < self.played);
            for n in &clip.notes[from..] {
                if begin + f64::from(n.start) > now {
                    break;
                }
                self.start_note(n, begin, out);
            }
        }
    }

    fn start_note(&mut self, n: &ClipNote, begin: f64, out: &mut impl FnMut(PhraseEvent)) {
        // xorshift32
        let mut x = self.random.max(1);
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.random = x;
        if n.velocity <= 0.0 || f64::from(x) / f64::from(u32::MAX) > f64::from(n.chance) {
            return;
        }
        let (key, velocity) = match self.key {
            Some((key, velocity)) if !self.settings.by_itself => (i32::from(key) - 60, velocity),
            _ => (0, 1.0),
        };
        let note = i32::from(n.note) + key + self.settings.transpose.clamp(-48, 48);
        let Ok(note) = u8::try_from(note) else { return };
        if note > 127 {
            return;
        }
        self.end_notes(out, |s| s.note == note);
        let new = Sounding {
            note,
            from: *n,
            end: begin + f64::from(n.start) + f64::from(n.length),
        };
        // With all places taken, the one that would end first makes room.
        let place = self.sounding.iter_mut().min_by(|a, b| {
            a.map_or(f64::MIN, |s| s.end)
                .total_cmp(&b.map_or(f64::MIN, |s| s.end))
        });
        if let Some(place) = place {
            if let Some(old) = place.replace(new) {
                out(PhraseEvent::Release(old.note));
            }
            out(PhraseEvent::Press(note, n.velocity * velocity));
        }
    }

    /// Pattern time of the next start or end of a note.
    fn next_event(&self, clip: &Clip) -> f64 {
        let beats = clip.beats as f64;
        let begin = (self.played / beats).floor() * beats;
        let after = clip
            .notes
            .iter()
            .skip(
                clip.notes
                    .partition_point(|n| begin + f64::from(n.start) < self.played),
            )
            .map(|n| begin + f64::from(n.start))
            .next();
        // At the latest where the pattern begins again.
        let first = clip.notes.first().map_or(0.0, |n| f64::from(n.start));
        let next = after.unwrap_or(begin + beats + first);
        let ends = self.sounding.iter().flatten().map(|s| s.end);
        ends.fold(next, f64::min)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: f32 = 48_000.0;
    /// Samples of a quarter note at 120 per minute.
    const BEAT: usize = 24_000;

    fn note(start: f32, length: f32, note: u8) -> ClipNote {
        ClipNote {
            start,
            length,
            note,
            velocity: 0.5,
            chance: 1.0,
        }
    }

    fn sequencer(notes: &[ClipNote], change: impl FnOnce(&mut ClipSettings)) -> Sequencer {
        let mut settings = ClipSettings {
            enabled: true,
            ..ClipSettings::default()
        };
        change(&mut settings);
        let mut s = Sequencer::default();
        s.set_clip(&Some(Arc::new(Clip::new(notes.to_vec(), 4))));
        s.set(settings);
        s
    }

    /// Everything that happens: (sample, note, pressed).
    fn run(s: &mut Sequencer, samples: usize) -> Vec<(usize, u8, bool)> {
        let (mut at, mut all) = (0, Vec::new());
        while at < samples {
            let available = (samples - at).min(32);
            let len = s.play(available, 120.0, RATE, |e| {
                all.push(match e {
                    PhraseEvent::Press(n, _) => (at, n, true),
                    PhraseEvent::Release(n) => (at, n, false),
                });
            });
            s.advance(len);
            at += len;
        }
        all
    }

    fn assert_events(got: &[(usize, u8, bool)], wanted: &[(usize, u8, bool)]) {
        assert_eq!(got.len(), wanted.len(), "{got:?}");
        for (g, w) in got.iter().zip(wanted) {
            assert!(
                g.0.abs_diff(w.0) <= 2 && (g.1, g.2) == (w.1, w.2),
                "{got:?}"
            );
        }
    }

    #[test]
    fn a_key_plays_the_pattern_in_its_pitch_and_again_and_again() {
        let mut s = sequencer(&[note(0.0, 0.5, 60), note(3.0, 2.0, 64)], |_| {});
        assert!(s.takes_keys());
        assert!(run(&mut s, BEAT).is_empty(), "no key, no sound");
        s.press(62, 1.0);
        let got = run(&mut s, 7 * BEAT);
        assert_events(
            &got,
            &[
                (0, 62, true),
                (BEAT / 2, 62, false),
                (3 * BEAT, 66, true),
                (4 * BEAT, 62, true),
                (9 * BEAT / 2, 62, false),
                (5 * BEAT, 66, false),
            ],
        );
        assert!((s.place().unwrap() - 3.0).abs() < 1.0e-3);
        s.lift(62);
        run(&mut s, 32);
        assert_eq!(s.place(), None);
        // From the start again.
        s.press(60, 1.0);
        assert_events(&run(&mut s, 100), &[(0, 60, true)]);
    }

    #[test]
    fn a_second_key_changes_the_pitch_and_not_the_time() {
        let mut s = sequencer(&[note(0.0, 0.5, 60), note(1.0, 0.5, 60)], |_| {});
        s.press(60, 1.0);
        run(&mut s, BEAT / 2 + 100);
        s.press(67, 1.0);
        s.lift(60);
        assert_events(&run(&mut s, BEAT / 2), &[(BEAT / 2 - 100, 67, true)]);
        s.lift(67);
        assert_events(&run(&mut s, 100), &[(0, 67, false)]);
    }

    #[test]
    fn it_follows_the_song_and_its_jumps() {
        let notes = [note(0.0, 1.0, 60), note(2.0, 1.0, 62)];
        let mut s = sequencer(&notes, |s| s.by_itself = true);
        assert!(!s.takes_keys());
        assert!(run(&mut s, BEAT).is_empty(), "the song stands still");
        // In the middle of the first note: it is not played late.
        s.follow(Some(8.5));
        let got = run(&mut s, 2 * BEAT);
        assert_events(&got, &[(3 * BEAT / 2, 62, true)]);
        s.follow(Some(4.0));
        assert_events(&run(&mut s, 100), &[(0, 62, false), (0, 60, true)]);
        s.follow(None);
        assert_events(&run(&mut s, 100), &[(0, 60, false)]);
    }

    #[test]
    fn rounding_of_the_song_position_repeats_and_loses_nothing() {
        let notes: Vec<_> = (0..16).map(|i| note(i as f32 / 4.0, 0.125, 60)).collect();
        let mut s = sequencer(&notes, |s| s.by_itself = true);
        let mut starts = 0;
        for block in 0..4_000 {
            let error = [1.0e-3, -1.0e-3, 0.0][block % 3];
            s.follow(Some(block as f64 * 0.01 + error));
            starts += run(&mut s, 240).iter().filter(|e| e.2).count();
        }
        assert!((159..=161).contains(&starts), "{starts}");
    }

    #[test]
    fn a_loop_of_the_song_plays_its_first_note_once() {
        // The song loops over 4 or 3 beats; its blocks of 512 samples do not fit into them.
        for (length, wanted) in [(4, 10), (3, 13)] {
            let notes = [note(0.0, 1.0, 60), note(3.5, 1.0, 62)];
            let mut s = sequencer(&notes, |s| s.by_itself = true);
            let (mut starts, mut shortest) = (0, usize::MAX);
            let mut since = 0;
            for block in 0..40 * BEAT / 512 {
                let beat = (block * 512) as f64 / BEAT as f64;
                s.follow(Some(beat % f64::from(length)));
                for (at, note, pressed) in run(&mut s, 512) {
                    let at = block * 512 + at;
                    if note == 60 && pressed {
                        starts += 1;
                        since = at;
                    } else if note == 60 {
                        shortest = shortest.min(at - since);
                    }
                }
            }
            assert!(
                (wanted..=wanted + 1).contains(&starts),
                "{length}: {starts}"
            );
            assert!(shortest.abs_diff(BEAT) <= 512, "{length}: {shortest}");
        }
    }

    #[test]
    fn a_key_pressed_again_at_once_ends_the_notes_before() {
        let mut s = sequencer(&[note(2.0, 2.0, 60)], |_| {});
        s.press(60, 1.0);
        run(&mut s, 3 * BEAT);
        s.lift(60);
        s.press(62, 1.0);
        assert_events(&run(&mut s, BEAT), &[(0, 60, false)]);
    }

    #[test]
    fn it_runs_without_a_song_and_ends_without_loop() {
        let notes = [note(1.0, 1.0, 60)];
        let by_itself = |s: &mut ClipSettings| (s.by_itself, s.running) = (true, true);
        let mut s = sequencer(&notes, by_itself);
        s.press(72, 1.0);
        let wanted = [
            (BEAT, 60, true),
            (2 * BEAT, 60, false),
            (5 * BEAT, 60, true),
        ];
        assert_events(&run(&mut s, 6 * BEAT - 100), &wanted);
        let mut s = sequencer(&notes, |s| {
            by_itself(s);
            s.looping = false;
        });
        assert_events(&run(&mut s, 12 * BEAT), &wanted[..2]);
    }

    #[test]
    fn speed_and_swing_move_the_notes() {
        let notes: Vec<_> = (0..4).map(|i| note(i as f32 / 4.0, 0.125, 60)).collect();
        let starts = |speed, swing| {
            let mut s = sequencer(&notes, |s| (s.speed, s.swing) = (speed, swing));
            s.press(60, 1.0);
            let all = run(&mut s, 2 * BEAT - 100);
            let starts = all.into_iter().filter(|e| e.2).map(|e| e.0);
            starts.collect::<Vec<_>>()
        };
        let near = |a: Vec<usize>, b: &[usize]| {
            assert!(a.len() == b.len() && a.iter().zip(b).all(|(a, b)| a.abs_diff(*b) <= 2));
        };
        near(starts(2, 0.0), &[0, 6_000, 12_000, 18_000]);
        near(starts(2, 1.0), &[0, 9_000, 12_000, 21_000]);
        near(starts(1, 0.0), &[0, 12_000, 24_000, 36_000]);
        near(starts(3, 0.0), &[0, 3_000, 6_000, 9_000]);
        let s = ClipSettings {
            swing: 0.7,
            ..Default::default()
        };
        for i in -100..100 {
            let t = f64::from(i) * 0.0317;
            assert!((s.straight(s.swung(t)) - t).abs() < 1.0e-9);
        }
    }

    #[test]
    fn chance_decides_how_often_a_note_plays() {
        for (chance, wanted) in [(0.0, 0..=0), (0.5, 400..=600), (1.0, 1_000..=1_000)] {
            let one = ClipNote {
                chance,
                ..note(0.0, 0.1, 60)
            };
            let mut s = sequencer(&[one], |s| s.speed = 4);
            s.press(60, 1.0);
            let all = run(&mut s, 1_000 * BEAT - 100);
            let count = all.iter().filter(|e| e.2).count();
            assert!(wanted.contains(&count), "{chance}: {count}");
        }
    }

    #[test]
    fn another_pattern_goes_on_at_the_same_time_and_ends_what_it_does_not_have() {
        let long = note(0.0, 4.0, 60);
        let mut s = sequencer(&[long, note(0.0, 4.0, 64)], |_| {});
        s.press(60, 1.0);
        run(&mut s, BEAT);
        let other = Clip::new(vec![long, note(1.5, 0.5, 67)], 4);
        assert!(!s.set_clip(&Some(Arc::new(other))));
        let got = run(&mut s, BEAT - 100);
        assert_events(&got, &[(0, 64, false), (BEAT / 2, 67, true)]);
        // An empty one gives the keys back.
        assert!(s.set_clip(&None) && !s.takes_keys());
    }

    #[test]
    fn hold_and_pedal_keep_it_going() {
        for by_pedal in [true, false] {
            let mut s = sequencer(&[note(0.0, 0.5, 60)], |s| s.hold = !by_pedal);
            s.set_pedal(by_pedal);
            s.press(60, 1.0);
            s.lift(60);
            assert_eq!(run(&mut s, 5 * BEAT).len(), 4);
            let hold = s.settings;
            s.set(ClipSettings {
                hold: false,
                ..hold
            });
            s.set_pedal(false);
            assert!(run(&mut s, 5 * BEAT).is_empty());
        }
    }

    #[test]
    fn every_note_ends_and_nonsense_is_harmless() {
        let many: Vec<_> = (0..2_000)
            .map(|i| note((i % 7) as f32 / 9.0, 9.0, (i % 128) as u8))
            .chain([
                note(f32::NAN, 1.0, 1),
                note(-3.0, -1.0, 1),
                note(1.0, 1.0, 200),
            ])
            .collect();
        let clip = Clip::new(many, 0);
        assert_eq!((clip.notes().len(), clip.beats()), (MAX_CLIP_NOTES, 1));
        let mut s = sequencer(&[], |s| {
            (s.speed, s.swing, s.transpose) = (99, f32::NAN, i32::MAX);
            s.by_itself = true;
        });
        s.set_clip(&Some(Arc::new(clip)));
        let mut down = [0_i32; 128];
        for beat in [0.0, f64::NAN, f64::INFINITY, -1.0e300, 1.0e300, 3.0] {
            s.follow(Some(beat));
            for (_, note, pressed) in run(&mut s, 5_000) {
                down[note as usize] += if pressed { 1 } else { -1 };
            }
        }
        s.follow(None);
        for (_, note, _) in run(&mut s, 1) {
            down[note as usize] -= 1;
        }
        assert_eq!(down, [0; 128]);
    }
}
