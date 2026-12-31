//! One note at a time, and gliding from note to note.

/// Glides shorter than this are none.
const SHORTEST_GLIDE: f32 = 0.001;

/// How notes follow each other.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct VoicingSettings {
    /// Only one note sounds at a time: the newest key that is held.
    pub mono: bool,
    /// With `mono`: a key pressed while another is held only changes the pitch. The envelopes
    /// go on.
    pub legato: bool,
    /// Seconds from one pitch to the next; 0 is a jump.
    pub glide_seconds: f32,
    /// Glides from the last note even if its key is up already.
    pub glide_always: bool,
}

/// The way of a pitch to its goal. Rests by default.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Glide {
    /// Semitones from the goal at the start.
    from: f32,
    /// Part of the way that is left, 1 to 0.
    left: f32,
    /// How much of it every sample takes.
    step: f32,
}

impl Glide {
    /// Starts `from` semitones away from the goal.
    pub fn new(from: f32, seconds: f32, sample_rate: f32) -> Self {
        let samples = seconds * sample_rate;
        // Also for nonsense.
        if !(seconds >= SHORTEST_GLIDE && samples.is_finite() && from.is_finite()) {
            return Self::default();
        }
        Self {
            from,
            left: 1.0,
            step: 1.0 / samples,
        }
    }

    /// Semitones from the goal now.
    pub fn offset(&self) -> f32 {
        self.from * self.left
    }

    /// Goes on by some samples.
    pub fn advance(&mut self, len: usize) {
        self.left = (self.left - self.step * len as f32).max(0.0);
    }
}

#[derive(Debug, Clone, Copy, Default)]
struct HeldKey {
    note: u8,
    velocity: f32,
    /// The key is up and only the pedal holds it.
    pedal: bool,
}

/// Keys that are held while only one note sounds, in the order they were pressed. There is
/// room for every key.
#[derive(Debug, Clone)]
pub struct HeldKeys {
    keys: [HeldKey; 128],
    count: usize,
}

impl Default for HeldKeys {
    fn default() -> Self {
        Self {
            keys: [HeldKey::default(); 128],
            count: 0,
        }
    }
}

impl HeldKeys {
    /// The newest one: its note and velocity.
    pub fn newest(&self) -> Option<(u8, f32)> {
        self.top().map(|k| (k.note, k.velocity))
    }

    /// Only the pedal holds the newest one.
    pub fn newest_is_sustained(&self) -> bool {
        self.top().is_some_and(|k| k.pedal)
    }

    fn top(&self) -> Option<&HeldKey> {
        self.keys.get(self.count.checked_sub(1)?)
    }

    /// Whether this key is among them.
    pub fn contains(&self, note: u8) -> bool {
        self.keys.iter().take(self.count).any(|k| k.note == note)
    }

    /// A key goes down.
    pub fn press(&mut self, note: u8, velocity: f32) {
        self.lift(note);
        if let Some(key) = self.keys.get_mut(self.count) {
            *key = HeldKey {
                note,
                velocity,
                pedal: false,
            };
            self.count += 1;
        }
    }

    /// A key goes up.
    pub fn lift(&mut self, note: u8) {
        self.keep(|k| k.note != note);
    }

    /// A key goes up while the pedal is down.
    pub fn sustain(&mut self, note: u8) {
        let mut keys = self.keys.iter_mut().take(self.count);
        if let Some(key) = keys.find(|k| k.note == note) {
            key.pedal = true;
        }
    }

    /// The pedal comes up.
    pub fn pedal_up(&mut self) {
        self.keep(|k| !k.pedal);
    }

    /// Forgets all.
    pub fn clear(&mut self) {
        self.count = 0;
    }

    fn keep(&mut self, stays: impl Fn(&HeldKey) -> bool) {
        let mut kept = 0;
        for i in 0..self.count.min(self.keys.len()) {
            if stays(&self.keys[i]) {
                self.keys[kept] = self.keys[i];
                kept += 1;
            }
        }
        self.count = kept;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_newest_held_key_counts() {
        let mut keys = HeldKeys::default();
        for (note, velocity) in [(1, 0.1), (2, 0.2), (3, 0.3), (1, 0.4)] {
            keys.press(note, velocity);
        }
        assert_eq!(keys.newest(), Some((1, 0.4)));
        keys.lift(1);
        assert_eq!(keys.newest(), Some((3, 0.3)));
        keys.sustain(3);
        assert!(keys.newest_is_sustained() && keys.contains(3));
        keys.pedal_up();
        assert_eq!(keys.newest(), Some((2, 0.2)));
        keys.lift(2);
        assert_eq!(keys.newest(), None);
        (0..=127).chain(0..=127).for_each(|n| keys.press(n, 1.0));
        assert_eq!((keys.count, keys.newest()), (128, Some((127, 1.0))));
    }

    #[test]
    fn a_glide_takes_its_time_and_nonsense_is_none() {
        let mut glide = Glide::new(-12.0, 0.1, 1_000.0);
        glide.advance(50);
        assert!((glide.offset() + 6.0).abs() < 1.0e-3);
        glide.advance(1_000);
        assert_eq!(glide.offset(), 0.0);
        for (from, seconds) in [
            (12.0, 0.0),
            (12.0, f32::NAN),
            (f32::INFINITY, 1.0),
            (1.0, f32::INFINITY),
        ] {
            assert_eq!(Glide::new(from, seconds, 48_000.0), Glide::default());
        }
    }
}
