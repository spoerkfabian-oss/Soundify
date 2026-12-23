//! The self-test phrase: a few seconds of notes that show quickly whether a sound works.
//! The "Self-test" button, the headless renderer and the reference test all play it.

/// Length of the phrase including time to fade out.
pub const SELF_TEST_SECONDS: f32 = 6.0;

/// (start in seconds, length in seconds, MIDI note, velocity). In order: a low note for the
/// bass, an arpeggio for the attack, very high notes that reveal aliasing, and a chord for
/// polyphony and headroom.
const PHRASE: [(f32, f32, u8, f32); 15] = [
    (0.00, 0.90, 36, 0.9),
    (1.00, 0.20, 60, 0.6),
    (1.20, 0.20, 63, 0.7),
    (1.40, 0.20, 67, 0.8),
    (1.60, 0.20, 72, 0.9),
    (1.80, 0.20, 84, 0.8),
    (2.00, 0.20, 96, 0.7),
    (2.20, 0.20, 103, 0.6),
    (2.40, 0.20, 108, 0.6),
    (3.00, 1.80, 36, 0.8),
    (3.00, 1.80, 48, 0.7),
    (3.00, 1.80, 55, 0.7),
    (3.00, 1.80, 60, 0.7),
    (3.00, 1.80, 63, 0.7),
    (3.00, 1.80, 70, 0.7),
];

/// A note event of the phrase.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PhraseEvent {
    /// Key pressed: note and velocity.
    Press(u8, f32),
    /// Key released.
    Release(u8),
}

/// Plays the phrase once.
#[derive(Debug, Clone, Copy)]
pub struct PhrasePlayer {
    sample_rate: f32,
    position: u64,
}

impl PhrasePlayer {
    /// Starts at the beginning.
    pub fn new(sample_rate: f32) -> Self {
        Self {
            sample_rate,
            position: 0,
        }
    }

    fn sample_at(&self, seconds: f32) -> u64 {
        (f64::from(seconds) * f64::from(self.sample_rate)) as u64
    }

    fn events(&self) -> impl Iterator<Item = (u64, PhraseEvent)> + '_ {
        PHRASE.iter().flat_map(|&(start, length, note, velocity)| {
            [
                (self.sample_at(start), PhraseEvent::Press(note, velocity)),
                (self.sample_at(start + length), PhraseEvent::Release(note)),
            ]
        })
    }

    /// Calls `play` for everything that happens exactly now.
    pub fn play_current(&self, mut play: impl FnMut(PhraseEvent)) {
        self.events()
            .filter(|(at, _)| *at == self.position)
            .for_each(|(_, event)| play(event));
    }

    /// Samples until the next event, at most `limit` and at least 1.
    pub fn until_next(&self, limit: usize) -> usize {
        self.events()
            .filter(|(at, _)| *at > self.position)
            .map(|(at, _)| (at - self.position) as usize)
            .fold(limit, usize::min)
            .max(1)
    }

    /// Moves on by `samples`.
    pub fn advance(&mut self, samples: usize) {
        self.position += samples as u64;
    }

    /// True once the last key was released.
    pub fn is_over(&self) -> bool {
        self.events().all(|(at, _)| at < self.position)
    }

    /// The notes the phrase uses (some more than once).
    pub fn notes() -> impl Iterator<Item = u8> {
        PHRASE.iter().map(|&(_, _, note, _)| note)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_pressed_key_is_released_whatever_the_block_size() {
        for limit in [1, 32, 1000] {
            let mut player = PhrasePlayer::new(8_000.0);
            let (mut pressed, mut released) = (0, 0);
            while !player.is_over() {
                player.play_current(|e| match e {
                    PhraseEvent::Press(..) => pressed += 1,
                    PhraseEvent::Release(_) => released += 1,
                });
                player.advance(player.until_next(limit));
            }
            assert_eq!((pressed, released), (PHRASE.len(), PHRASE.len()));
        }
    }
}
