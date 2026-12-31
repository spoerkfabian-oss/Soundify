//! How the app plays, whatever the sound is. Not a part of sounds or projects.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use soundify_dsp::MAX_VOICES;

/// How the force of a key press becomes loudness.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Touch {
    /// Loud notes come easily.
    Light,
    /// As the keyboard sends it.
    #[default]
    Normal,
    /// Loud notes need force.
    Heavy,
    /// Every note is as loud as can be.
    Full,
}

impl Touch {
    /// All of them.
    pub const ALL: [Self; 4] = [Self::Light, Self::Normal, Self::Heavy, Self::Full];

    /// Name for people, also in the saved settings.
    pub fn name(self) -> &'static str {
        match self {
            Self::Light => "Light",
            Self::Normal => "Normal",
            Self::Heavy => "Heavy",
            Self::Full => "Always full",
        }
    }

    /// Changes a velocity from 1 to 127.
    pub fn apply(self, velocity: u8) -> u8 {
        let exponent = match self {
            Self::Light => 0.6,
            Self::Normal => return velocity,
            Self::Heavy => 1.6,
            Self::Full => return 127,
        };
        let v = (f32::from(velocity) / 127.0).powf(exponent) * 127.0;
        v.round().clamp(1.0, 127.0) as u8
    }
}

/// The rules, changed by the settings window and read by keyboards and audio thread.
#[derive(Debug)]
pub struct PlayerRules {
    voices: AtomicU32,
    no_vibrato: AtomicBool,
    /// 1 to 16, or 0 for all.
    channel: AtomicU32,
    touch: AtomicU32,
}

impl Default for PlayerRules {
    fn default() -> Self {
        Self {
            voices: AtomicU32::new(MAX_VOICES as u32),
            no_vibrato: AtomicBool::new(false),
            channel: AtomicU32::new(0),
            touch: AtomicU32::new(Touch::default() as u32),
        }
    }
}

impl PlayerRules {
    /// Most notes at a time.
    pub fn voices(&self) -> usize {
        self.voices.load(Ordering::Relaxed) as usize
    }

    /// Changes [`Self::voices`].
    pub fn set_voices(&self, count: usize) {
        let count = count.clamp(1, MAX_VOICES);
        self.voices.store(count as u32, Ordering::Relaxed);
    }

    /// Whether the mod wheel makes a vibrato. What it is assigned to moves in any case.
    pub fn vibrato(&self) -> bool {
        !self.no_vibrato.load(Ordering::Relaxed)
    }

    /// Changes [`Self::vibrato`].
    pub fn set_vibrato(&self, on: bool) {
        self.no_vibrato.store(!on, Ordering::Relaxed);
    }

    /// The only MIDI channel that MIDI keyboards may use, 1 to 16. `None` for all.
    pub fn channel(&self) -> Option<u8> {
        u8::try_from(self.channel.load(Ordering::Relaxed))
            .ok()
            .filter(|c| (1..=16).contains(c))
    }

    /// Changes [`Self::channel`].
    pub fn set_channel(&self, channel: Option<u8>) {
        let channel = channel.map_or(0, u32::from);
        self.channel.store(channel, Ordering::Relaxed);
    }

    /// The touch of MIDI keyboards.
    pub fn touch(&self) -> Touch {
        let which = self.touch.load(Ordering::Relaxed) as usize;
        Touch::ALL.get(which).copied().unwrap_or_default()
    }

    /// Changes [`Self::touch`].
    pub fn set_touch(&self, touch: Touch) {
        self.touch.store(touch as u32, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_touch_keeps_the_order_and_never_makes_a_press_silent() {
        for touch in Touch::ALL {
            let all: Vec<u8> = (1..=127).map(|v| touch.apply(v)).collect();
            assert!(all.iter().all(|v| (1..=127).contains(v)));
            assert!(all.is_sorted());
            assert_eq!(all.last(), Some(&127));
            let rules = PlayerRules::default();
            rules.set_touch(touch);
            assert_eq!(rules.touch(), touch);
        }
        assert!(Touch::Light.apply(60) > 60 && Touch::Heavy.apply(60) < 60);
    }
}
