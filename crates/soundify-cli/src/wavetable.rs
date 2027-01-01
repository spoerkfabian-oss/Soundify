//! Own wavetables from files, harmonics or samples.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{anyhow, bail, ensure, Context, Result};
use serde_json::Value;
use soundify_model::{Formula, Morph, OwnTable, FRAME_LEN, MAX_FRAMES};

/// Harmonics that a frame can name.
const MOST_HARMONICS: usize = 512;

/// Frames that a formula draws if nothing else is asked for.
const FORMULA_FRAMES: usize = 32;

/// Replaced tables that are kept.
const KEPT: usize = 30;

/// Writes a table as a WAV file that can be loaded again.
pub fn write(table: &OwnTable, path: &Path) -> Result<()> {
    // The rate means nothing for single cycles; the app writes the same one.
    let samples = table.frames().iter().flatten().copied();
    Ok(soundify_files::write(path, 44_100, 1, samples)?)
}

/// Saves a table that is about to be replaced, for the person may have drawn it by hand.
/// Returns the file. Only the newest ones stay.
pub fn keep(table: &OwnTable) -> Result<PathBuf> {
    let beside = match cfg!(test) {
        true => std::env::temp_dir().join("soundify-test").join("file"),
        false => soundify_remote::default_file(),
    };
    let folder = beside.with_file_name("replaced-wavetables");
    std::fs::create_dir_all(&folder)?;
    let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_micros();
    let file = folder.join(format!("{now}.wav"));
    write(table, &file).context("the old wavetable could not be kept, so it stays")?;
    let mut files: Vec<PathBuf> = std::fs::read_dir(&folder)?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|e| e == "wav"))
        .collect();
    files.sort();
    for old in files.iter().rev().skip(KEPT) {
        // Left over at worst.
        let _ = std::fs::remove_file(old);
    }
    Ok(file)
}

/// The table that the arguments of `make_wavetable` describe.
pub fn from_arguments(arguments: &Value) -> Result<OwnTable> {
    let name = arguments["name"].as_str().unwrap_or("My wavetable");
    let frames = &arguments["frames"];
    if !arguments["formula"].is_null() {
        ensure!(frames.is_null(), "give either frames or a formula");
        let formula = arguments["formula"].as_str();
        let formula = Formula::read(formula.context("formula must be a text")?);
        let formula = formula.map_err(|e| anyhow!("formula: {e}"))?;
        let count = frame_count(arguments, 1)?.unwrap_or(FORMULA_FRAMES);
        return Ok(OwnTable::from_formula(name, count, &formula));
    }
    let frames = frames.as_array().context("frames must be a list")?;
    ensure!(
        (1..=MAX_FRAMES).contains(&frames.len()),
        "a wavetable has 1 to {MAX_FRAMES} frames"
    );
    let frames = frames
        .iter()
        .enumerate()
        .map(|(i, frame)| read_frame(frame).with_context(|| format!("frame {}", i + 1)))
        .collect::<Result<Vec<_>>>()?;
    let count = frame_count(arguments, frames.len())?.unwrap_or(frames.len());
    let morph = match arguments["morph"].as_str() {
        None | Some("crossfade") => Morph::Crossfade,
        Some("spectral") => Morph::Spectral,
        Some(_) => bail!("morph must be crossfade or spectral"),
    };
    Ok(OwnTable::new(name, &frames).filled_up(count, morph))
}

/// `morph_to`, if it is given.
fn frame_count(arguments: &Value, least: usize) -> Result<Option<usize>> {
    let given = &arguments["morph_to"];
    if given.is_null() {
        return Ok(None);
    }
    let count = given.as_u64().map(|n| n as usize);
    let count = count.filter(|n| (least..=MAX_FRAMES).contains(n));
    let count = count.with_context(|| format!("morph_to must be {least} to {MAX_FRAMES}"));
    count.map(Some)
}

fn read_frame(frame: &Value) -> Result<Vec<f32>> {
    let numbers = |list: &Value, most: usize| -> Result<Vec<f32>> {
        let list = list.as_array().context("must be a list of numbers")?;
        ensure!(
            (1..=most).contains(&list.len()),
            "needs 1 to {most} numbers"
        );
        list.iter()
            .map(|n| {
                n.as_f64()
                    .map(|n| n as f32)
                    .context("must be a list of numbers")
            })
            .collect()
    };
    match (&frame["harmonics"], &frame["samples"]) {
        (list, Value::Null) if !list.is_null() => Ok(from_harmonics(
            &numbers(list, MOST_HARMONICS).context("harmonics")?,
        )),
        // Brought to the length of the others, so that they can be mixed.
        (Value::Null, list) if !list.is_null() => {
            let samples = numbers(list, FRAME_LEN).context("samples")?;
            Ok(OwnTable::new("", &[samples]).frames()[0].clone())
        }
        _ => bail!("needs either harmonics or samples"),
    }
}

/// A sum of sines at full level; the first number is the fundamental.
fn from_harmonics(levels: &[f32]) -> Vec<f32> {
    let mut cycle: Vec<f32> = (0..FRAME_LEN)
        .map(|i| {
            let phase = std::f32::consts::TAU * i as f32 / FRAME_LEN as f32;
            let partial = |(h, level): (usize, &f32)| level * ((h + 1) as f32 * phase).sin();
            levels.iter().enumerate().map(partial).sum()
        })
        .collect();
    let peak = cycle.iter().fold(0.0_f32, |p, s| p.max(s.abs()));
    if peak > 1.0e-6 {
        cycle.iter_mut().for_each(|s| *s /= peak);
    }
    cycle
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn frames_change_evenly_into_each_other() {
        let table = from_arguments(&json!({
            "frames": [{"harmonics": [1]}, {"harmonics": [0, 1]}], "morph_to": 5
        }))
        .unwrap();
        assert_eq!(table.frames().len(), 5);
        let at_eighth = |frame: usize| table.frames()[frame][FRAME_LEN / 8];
        let (first, last) = (std::f32::consts::FRAC_1_SQRT_2, 1.0);
        for i in 0..5 {
            let wanted = first + (last - first) * i as f32 / 4.0;
            assert!((at_eighth(i) - wanted).abs() < 1.0e-3, "frame {i}");
        }
    }

    #[test]
    fn a_short_drawn_cycle_and_harmonics_can_be_mixed() {
        let frames = json!([{"samples": [0, 1, 0, -1]}, {"harmonics": [1]}]);
        let table = from_arguments(&json!({ "frames": frames })).unwrap();
        assert!((table.frames()[0][FRAME_LEN / 4] - table.frames()[1][FRAME_LEN / 4]).abs() < 0.01);
    }

    #[test]
    fn a_formula_makes_a_table() {
        let make = |more: Value| {
            let mut arguments = json!({"formula": "sin(w) * y"});
            for (name, value) in more.as_object().unwrap() {
                arguments[name] = value.clone();
            }
            from_arguments(&arguments)
        };
        let table = make(json!({})).unwrap();
        assert_eq!(table.frames().len(), FORMULA_FRAMES);
        assert!((table.frames()[31][FRAME_LEN / 4] - 1.0).abs() < 1.0e-3);
        assert_eq!(make(json!({"morph_to": 1})).unwrap().frames().len(), 1);
        for bad in [
            json!({"formula": "sin("}),
            json!({"formula": 3}),
            json!({"morph_to": 0}),
            json!({"frames": [{"harmonics": [1]}]}),
        ] {
            assert!(make(bad.clone()).is_err(), "{bad}");
        }
    }

    #[test]
    fn nonsense_is_refused() {
        for frames in [
            json!([]),
            json!([{}]),
            json!([{"harmonics": []}]),
            json!([{"samples": ["a"]}]),
            json!(5),
        ] {
            assert!(
                from_arguments(&json!({ "frames": frames })).is_err(),
                "{frames}"
            );
        }
        let one = json!([{"harmonics": [1]}]);
        assert!(from_arguments(&json!({"frames": one, "morph_to": 65})).is_err());
    }
}
