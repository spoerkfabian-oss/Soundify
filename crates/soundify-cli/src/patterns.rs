//! The patterns of the sequencer, as people and assistants write them.

use std::sync::Arc;

use anyhow::{ensure, Context, Result};
use serde_json::{json, Map, Value};
use soundify_dsp::{Clip, ClipNote, CLIP_COUNT, MAX_CLIP_BEATS, MAX_CLIP_NOTES, MIN_NOTE_BEATS};

use crate::phrase::{key, VELOCITY};
use crate::session::{short, Sound};

/// Help for the argument `patterns`.
pub const PATTERNS: &str = "Patterns by their number, \"1\" to \"12\"; null empties one: \
    {\"1\": {\"beats\": 4, \"notes\": [{\"key\": \"C3\" or 48, \"start\": 0, \"length\": 0.25, \
    \"velocity\": 0 to 1 (0.8), \"chance\": 0 to 1 that it plays (1)}]}}. beats is the length of the \
    pattern, 1 to 64; start and length of a note are in beats (quarter notes), 0.25 is a sixteenth";

/// The patterns that have been touched, by number. They can be given to [`read`] again.
pub fn describe(sound: &Sound) -> Result<Value> {
    let clips = sound.clips()?;
    let patterns: Map<_, _> = (0..CLIP_COUNT)
        .map(|which| (which, clips.get(which)))
        .filter(|(_, clip)| **clip != Clip::default())
        .map(|(which, clip)| {
            let notes = clip.notes().iter().map(|n| {
                json!({
                    "key": n.note,
                    // Exact, or the shortest note would come out as too short.
                    "start": n.start,
                    "length": n.length,
                    "velocity": short(n.velocity),
                    "chance": short(n.chance),
                })
            });
            let notes: Vec<Value> = notes.collect();
            let pattern = json!({"beats": clip.beats(), "notes": notes});
            ((which + 1).to_string(), pattern)
        })
        .collect();
    Ok(patterns.into())
}

/// Reads the argument `patterns` and returns all patterns as text for the app; those that are
/// not given stay as they are in the sound.
pub fn read(sound: &Sound, patterns: &Value) -> Result<Option<String>> {
    let given = patterns.as_object().context("patterns must be an object")?;
    ensure!(!given.is_empty(), "no patterns given");
    let clips = sound.clips()?;
    for (number, pattern) in given {
        let which = (1..=CLIP_COUNT).find(|n| n.to_string() == *number);
        let which = which
            .with_context(|| format!("there is no pattern '{number}', only 1 to {CLIP_COUNT}"))?;
        let clip = read_pattern(pattern).with_context(|| format!("pattern {number}"))?;
        clips.set(which - 1, Arc::new(clip));
    }
    Ok(clips.save())
}

fn read_pattern(value: &Value) -> Result<Clip> {
    if value.is_null() {
        return Ok(Clip::default());
    }
    only(value, &["beats", "notes"])?;
    let beats = value["beats"].as_u64().map(|b| b as usize);
    let beats = beats.filter(|b| (1..=MAX_CLIP_BEATS).contains(b));
    let beats = beats
        .with_context(|| format!("beats must be a whole number from 1 to {MAX_CLIP_BEATS}"))?;
    let notes = value["notes"].as_array().context("notes must be a list")?;
    ensure!(
        notes.len() <= MAX_CLIP_NOTES,
        "more than {MAX_CLIP_NOTES} notes"
    );
    let notes = notes
        .iter()
        .enumerate()
        .map(|(i, n)| read_note(n, beats).with_context(|| format!("note {}", i + 1)))
        .collect::<Result<Vec<_>>>()?;
    Ok(Clip::new(notes, beats))
}

/// Strict, because [`Clip::new`] silently drops or moves what does not fit.
fn read_note(value: &Value, beats: usize) -> Result<ClipNote> {
    only(value, &["key", "start", "length", "velocity", "chance"])?;
    let number = |name: &str, default: Option<f64>, low: f64, high: f64| {
        let given = match &value[name] {
            Value::Null => default,
            given => given.as_f64(),
        };
        let fits = given.filter(|n| (low..=high).contains(n));
        fits.with_context(|| format!("{name} must be a number from {low} to {high}"))
            .map(|n| n as f32)
    };
    let end = beats as f64;
    let start = number("start", None, 0.0, end)?;
    ensure!(
        start < beats as f32,
        "it starts at the end of the pattern or later"
    );
    Ok(ClipNote {
        start,
        length: number("length", None, f64::from(MIN_NOTE_BEATS), end)?,
        note: key(&value["key"])?,
        velocity: number("velocity", Some(VELOCITY), 0.0, 1.0)?,
        chance: number("chance", Some(1.0), 0.0, 1.0)?,
    })
}

fn only(value: &Value, names: &[&str]) -> Result<()> {
    let fields = value.as_object().context("it must be an object")?;
    for name in fields.keys() {
        ensure!(
            names.contains(&name.as_str()),
            "'{name}' is not one of: {}",
            names.join(", ")
        );
    }
    Ok(())
}
