//! Notes as people write them.

use anyhow::{bail, ensure, Context, Result};
use serde_json::Value;
use soundify_remote::{Note, LONGEST_PHRASE, MOST_NOTES};

/// Velocity of a note without one.
pub const VELOCITY: f64 = 0.8;

/// Reads the argument `notes`. Without it: one C4 of one second.
pub fn read(notes: &Value) -> Result<Vec<Note>> {
    let list = match notes {
        Value::Null => return Ok(vec![note(60, 0.0, 1.0, VELOCITY)]),
        Value::Array(list) => list,
        _ => bail!("notes must be a list"),
    };
    ensure!(!list.is_empty(), "notes is empty");
    ensure!(list.len() <= MOST_NOTES, "more than {MOST_NOTES} notes");
    list.iter()
        .enumerate()
        .map(|(i, value)| read_note(value).with_context(|| format!("note {}", i + 1)))
        .collect()
}

fn read_note(value: &Value) -> Result<Note> {
    // Just a key: the shortest way to write a chord.
    if !value.is_object() {
        return Ok(note(key(value)?, 0.0, 1.0, VELOCITY));
    }
    for name in value.as_object().into_iter().flat_map(|o| o.keys()) {
        let known = ["key", "start", "length", "velocity"].contains(&name.as_str());
        ensure!(known, "'{name}' is not key, start, length or velocity");
    }
    let number = |name: &str, default: f64, max: f64| match &value[name] {
        Value::Null => Ok(default),
        given => given
            .as_f64()
            .filter(|n| (0.0..=max).contains(n))
            .with_context(|| format!("{name} must be a number from 0 to {max}")),
    };
    let longest = f64::from(LONGEST_PHRASE);
    let start = number("start", 0.0, longest)?;
    let length = number("length", 1.0, longest)?;
    ensure!(start + length <= longest, "ends after {longest} seconds");
    let velocity = number("velocity", VELOCITY, 1.0)?;
    Ok(note(key(&value["key"])?, start, length, velocity))
}

fn note(key: u8, start: f64, length: f64, velocity: f64) -> Note {
    Note {
        key,
        start: start as f32,
        length: length as f32,
        velocity: velocity as f32,
    }
}

/// 60 or "C4", "F#2", "Bb3".
pub fn key(value: &Value) -> Result<u8> {
    let key = match value {
        Value::Number(n) => n.as_i64(),
        Value::String(name) => named_key(name),
        _ => None,
    };
    key.filter(|k| (0..=127).contains(k))
        .map(|k| k as u8)
        .with_context(|| format!("{value} is not a key (0 to 127, or a name like C4 or F#2)"))
}

fn named_key(name: &str) -> Option<i64> {
    let mut rest = name.trim().chars();
    let step = match rest.next()?.to_ascii_uppercase() {
        'C' => 0,
        'D' => 2,
        'E' => 4,
        'F' => 5,
        'G' => 7,
        'A' => 9,
        'B' => 11,
        _ => return None,
    };
    let rest = rest.as_str();
    let (shift, octave) = match rest.chars().next()? {
        '#' => (1, &rest[1..]),
        'b' => (-1, &rest[1..]),
        _ => (0, rest),
    };
    let octave: i64 = octave.parse().ok().filter(|o| (-1..=9).contains(o))?;
    Some((octave + 1) * 12 + step + shift)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn keys_have_names_and_numbers() {
        for (name, number) in [("C4", 60), ("a4", 69), ("F#2", 42), ("Bb3", 58), ("C-1", 0)] {
            assert_eq!(key(&json!(name)).unwrap(), number, "{name}");
        }
        for nonsense in [
            json!("H4"),
            json!("C"),
            json!(128),
            json!("C#99"),
            json!("é"),
            json!([]),
        ] {
            assert!(key(&nonsense).is_err(), "{nonsense}");
        }
    }

    #[test]
    fn wrong_notes_are_named() {
        let problem = read(&json!(["C4", {"key": "C4", "lenght": 2}])).unwrap_err();
        assert!(format!("{problem:#}").contains("note 2: 'lenght'"));
        assert!(read(&json!([{"key": 60, "start": 100, "length": 100}])).is_err());
        assert!(read(&json!([])).is_err());
    }
}
