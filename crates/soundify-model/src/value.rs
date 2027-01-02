//! Conversion between knob positions (0 to 1), real values and text.

/// How a knob position maps to the parameter's real value.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Curve {
    /// Even over the whole range.
    Linear {
        /// Value at 0.
        min: f32,
        /// Value at 1.
        max: f32,
    },
    /// Starts at 0 with finer control over small values: `max * position ^ exponent`.
    Power {
        /// Value at 1.
        max: f32,
        /// Above 1.
        exponent: f32,
    },
    /// Every part of the way multiplies by the same factor, for frequencies.
    Exponential {
        /// Value at 0, above 0.
        min: f32,
        /// Value at 1.
        max: f32,
    },
    /// Whole numbers.
    Steps {
        /// Value at 0.
        min: i32,
        /// Value at 1.
        max: i32,
    },
}

impl Curve {
    /// Real value at a knob position. Anything outside 0 to 1 is limited to that range.
    pub fn value(&self, position: f32) -> f32 {
        let p = position.clamp(0.0, 1.0);
        match *self {
            Curve::Linear { min, max } => min + (max - min) * p,
            Curve::Power { max, exponent } => max * p.powf(exponent),
            Curve::Exponential { min, max } => min * (max / min).powf(p),
            Curve::Steps { min, max } => (min as f32 + (max - min) as f32 * p).round(),
        }
    }

    /// Knob position of a real value, limited to 0 to 1.
    pub fn position(&self, value: f32) -> f32 {
        let p = match *self {
            Curve::Linear { min, max } => (value - min) / (max - min),
            Curve::Power { max, exponent } => (value / max).max(0.0).powf(1.0 / exponent),
            Curve::Exponential { min, max } => (value.max(min) / min).ln() / (max / min).ln(),
            Curve::Steps { min, max } => (value.round() - min as f32) / (max - min) as f32,
        };
        p.clamp(0.0, 1.0)
    }

    /// Number of steps between the smallest and largest value; `None` if continuous.
    pub fn step_count(&self) -> Option<i32> {
        match *self {
            Curve::Steps { min, max } => Some(max - min),
            _ => None,
        }
    }
}

/// How a real value is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    /// 0.25 as "25 %".
    Percent,
    /// Panning: -0.5 as "50 L".
    Pan,
    /// Linear gain in decibels.
    Decibels,
    /// "440 Hz", "1.50 kHz".
    Hertz,
    /// "12.0 ct".
    Cents,
    /// "+7 st".
    Semitones,
    /// "+7.00 st".
    Pitch,
    /// "-1 oct".
    Octaves,
    /// Milliseconds below one second.
    Seconds,
    /// "4.0 : 1", of a compressor.
    Ratio,
    /// Name of a key: 60 is "C4".
    Key,
    /// A plain whole number.
    Count,
    /// "On" or "Off".
    Switch,
    /// Name from a list, by its place.
    Choice(&'static [&'static str]),
}

/// Names of the keys of an octave.
const KEYS: [&str; 12] = [
    "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
];

impl Format {
    /// Text for `value`.
    pub fn text(&self, value: f32) -> String {
        match self {
            Format::Percent => format!("{:.0} %", value * 100.0),
            Format::Pan => match (value * 100.0).round() as i32 {
                0 => "C".into(),
                p if p < 0 => format!("{} L", -p),
                p => format!("{p} R"),
            },
            Format::Decibels if value < 1.0e-4 => "-inf dB".into(),
            // Adding 0 turns "-0.0" into "0.0".
            Format::Decibels => {
                format!("{:.1} dB", (200.0 * value.log10()).round() / 10.0 + 0.0)
            }
            Format::Hertz if value < 9.995 => format!("{value:.2} Hz"),
            Format::Hertz if value < 999.5 => format!("{value:.0} Hz"),
            Format::Hertz if value < 9_995.0 => format!("{:.2} kHz", value / 1000.0),
            Format::Hertz => format!("{:.1} kHz", value / 1000.0),
            Format::Cents => format!("{:.1} ct", (value * 10.0).round() / 10.0 + 0.0),
            Format::Semitones => format!("{:+} st", value as i32),
            Format::Pitch => format!("{:+.2} st", value + 0.0),
            Format::Octaves => format!("{:+} oct", value as i32),
            Format::Seconds if value < 0.9995 => format!("{:.0} ms", value * 1000.0),
            Format::Seconds => format!("{value:.2} s"),
            Format::Ratio => format!("{value:.1} : 1"),
            Format::Key => {
                let key = value.clamp(0.0, 127.0) as usize;
                format!("{}{}", KEYS[key % 12], key as i32 / 12 - 1)
            }
            Format::Count => format!("{value:.0}"),
            Format::Switch => if value >= 0.5 { "On" } else { "Off" }.into(),
            // Places that are kept for later names do the same as the last one.
            Format::Choice(names) => names
                .get(value.max(0.0) as usize)
                .or(names.last())
                .copied()
                .unwrap_or("?")
                .into(),
        }
    }

    /// Text with more digits than [`Format::text`] has room for.
    pub fn exact(&self, value: f32) -> String {
        // Adding 0 turns "-0.0" into "0.0".
        let rounded = |x: f32, parts: f32| (x * parts).round() / parts + 0.0;
        match self {
            Format::Percent => format!("{:.1} %", rounded(value * 100.0, 10.0)),
            Format::Pan => match rounded(value * 100.0, 10.0) {
                p if p < 0.0 => format!("{:.1} L", -p),
                p if p > 0.0 => format!("{p:.1} R"),
                _ => "C".into(),
            },
            Format::Decibels if value >= 1.0e-4 => {
                format!("{:.2} dB", rounded(20.0 * value.log10(), 100.0))
            }
            Format::Hertz if value < 9.995 => format!("{value:.3} Hz"),
            Format::Hertz if value < 999.95 => format!("{value:.1} Hz"),
            Format::Hertz => format!("{value:.0} Hz"),
            Format::Cents => format!("{:.2} ct", rounded(value, 100.0)),
            Format::Seconds if value < 0.99995 => format!("{:.1} ms", value * 1000.0),
            Format::Seconds => format!("{value:.3} s"),
            Format::Ratio => format!("{value:.2} : 1"),
            Format::Pitch => format!("{:+.3} st", rounded(value, 1000.0)),
            _ => self.text(value),
        }
    }

    /// Reads text as [`Format::text`] writes it; the unit may be left out. `None` if it
    /// makes no sense.
    pub fn parse(&self, text: &str) -> Option<f32> {
        let text = text.trim().to_lowercase();
        let digits = text
            .find(|c: char| !matches!(c, '0'..='9' | '.' | '-' | '+'))
            .unwrap_or(text.len());
        let (number, unit) = text.split_at(digits);
        let unit = unit.trim();
        let number = number.parse::<f32>();
        Some(match self {
            Format::Percent => number.ok()? / 100.0,
            Format::Pan => match unit {
                "c" => 0.0,
                "" | "%" => number.ok()? / 100.0,
                // Also "50 left" and "50 links".
                _ if unit.starts_with('l') => -number.ok()?.abs() / 100.0,
                _ if unit.starts_with('r') => number.ok()?.abs() / 100.0,
                _ => return None,
            },
            Format::Decibels if text.starts_with("-inf") => 0.0,
            Format::Decibels => 10.0_f32.powf(number.ok()? / 20.0),
            // Also the number of the key.
            Format::Key if number.is_err() => {
                let letters = text
                    .find(|c: char| c == '-' || c.is_ascii_digit())
                    .unwrap_or(text.len());
                let (name, octave) = text.split_at(letters);
                let place = KEYS.iter().position(|k| k.eq_ignore_ascii_case(name))?;
                (octave.parse::<i8>().ok()? as f32 + 1.0) * 12.0 + place as f32
            }
            Format::Seconds if unit == "ms" => number.ok()? / 1000.0,
            Format::Hertz if unit.starts_with('k') => number.ok()? * 1000.0,
            Format::Switch => match text.as_str() {
                "on" | "1" => 1.0,
                "off" | "0" => 0.0,
                _ => return None,
            },
            Format::Choice(names) => {
                names.iter().position(|n| n.eq_ignore_ascii_case(&text))? as f32
            }
            _ => number.ok()?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sides_are_understood_however_they_are_written() {
        let pan = |text: &str| Format::Pan.parse(text);
        for left in ["50 L", "-50 L", "50 left", "50 links", "-50"] {
            assert_eq!(pan(left), Some(-0.5), "{left}");
        }
        for right in ["50 R", "50 rechts", "50", "+50"] {
            assert_eq!(pan(right), Some(0.5), "{right}");
        }
        assert_eq!((pan("C"), pan("50 x")), (Some(0.0), None));
    }

    const CHOICE: Format = Format::Choice(&["Saw", "Saw to Square"]);

    #[test]
    fn exact_text_has_more_digits() {
        for (format, value, text) in [
            (Format::Percent, 0.1234, "12.3 %"),
            (Format::Pan, -0.505, "50.5 L"),
            (Format::Pan, 0.0001, "C"),
            (Format::Decibels, 1.0, "0.00 dB"),
            (Format::Decibels, 0.0, "-inf dB"),
            (Format::Hertz, 0.1234, "0.123 Hz"),
            (Format::Hertz, 888.84, "888.8 Hz"),
            (Format::Hertz, 999.96, "1000 Hz"),
            (Format::Hertz, 12_345.0, "12345 Hz"),
            (Format::Cents, -0.001, "0.00 ct"),
            (Format::Seconds, 0.0123, "12.3 ms"),
            (Format::Seconds, 1.2341, "1.234 s"),
            (Format::Semitones, 7.0, "+7 st"),
            (Format::Pitch, -0.0001, "+0.000 st"),
        ] {
            assert_eq!(format.exact(value), text);
        }
    }

    #[test]
    fn text_shows_the_unit_people_expect() {
        for (format, value, text) in [
            (Format::Percent, 0.25, "25 %"),
            (Format::Pan, -0.5, "50 L"),
            (Format::Pan, 0.0, "C"),
            (Format::Decibels, 1.0, "0.0 dB"),
            (Format::Decibels, 0.9999, "0.0 dB"),
            (Format::Decibels, 0.0, "-inf dB"),
            (Format::Seconds, 0.005, "5 ms"),
            (Format::Seconds, 0.9999, "1.00 s"),
            (Format::Semitones, 7.0, "+7 st"),
            (Format::Pitch, -7.25, "-7.25 st"),
            (Format::Cents, -0.01, "0.0 ct"),
            (CHOICE, 1.0, "Saw to Square"),
            (CHOICE, 99.0, "Saw to Square"),
            (Format::Ratio, 4.0, "4.0 : 1"),
            (Format::Key, 60.0, "C4"),
            (Format::Key, 1.0, "C#-1"),
        ] {
            assert_eq!(format.text(value), text);
        }
    }

    #[test]
    fn nonsense_is_not_a_value() {
        for f in [
            Format::Percent,
            Format::Pan,
            Format::Seconds,
            Format::Key,
            CHOICE,
        ] {
            assert_eq!(f.parse("banana"), None, "{f:?}");
            assert_eq!(f.parse(""), None, "{f:?}");
        }
    }
}
