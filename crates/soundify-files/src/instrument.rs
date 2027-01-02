//! Loading instruments with all their recordings.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::SystemTime;

use soundify_dsp::{Multisample, Recording};
use soundify_model::{InstrumentSource, LoadedInstrument};

use crate::catalog::{built_in, catalog_file};
use crate::limited::read_within;
use crate::sfz::{parse_sfz, Loop, Region};
use crate::wav::{parse_recording, WavRecording};

/// Longer recordings are cut.
const MAX_SECONDS: f32 = 60.0;
/// Memory for one instrument.
const MAX_BYTES: usize = 1_500_000_000;
/// Larger ones are no lists of recordings.
const MAX_TEXT: u64 = 16_000_000;
/// Files above this size are read one after the other, or several together could take far more
/// memory than [`MAX_BYTES`] before it is noticed.
const LARGE_FILE: u64 = 32_000_000;
/// Larger files are no single tones.
const MAX_FILE: u64 = 400_000_000;

/// Why an instrument cannot be loaded.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum InstrumentError {
    /// The file is gone or cannot be opened.
    #[error("cannot open {0}")]
    NoFile(String),
    /// See [`has_drive`].
    #[error("instruments in a network need a drive letter (Windows: Map network drive)")]
    Network,
    /// Text without anything to play.
    #[error("no recordings are named in this file")]
    Empty,
    /// None of its recordings can be read.
    #[error("none of its recordings can be read, for example {0}")]
    NoRecordings(String),
    /// More than [`MAX_BYTES`].
    #[error("the instrument is too large (more than 1.5 GB)")]
    TooLarge,
    /// One of the list that is not on this computer.
    #[error("not on this computer yet")]
    NotDownloaded,
    /// A name that this version does not know.
    #[error("this version of Soundify does not know it")]
    Unknown,
}

/// Loads an instrument from wherever it is, for
/// [`InstrumentStore::set_loader`](soundify_model::InstrumentStore::set_loader).
pub fn load_instrument(source: &InstrumentSource) -> Result<LoadedInstrument, String> {
    let loaded = match source {
        InstrumentSource::BuiltIn(id) => load_built_in(id),
        InstrumentSource::Catalog(id) => load_from_catalog(id),
        // Before anything touches the path.
        InstrumentSource::File(path) if cfg!(windows) && !has_drive(path) => {
            Err(InstrumentError::Network)
        }
        InstrumentSource::File(path) => load_sfz(Path::new(path)),
    };
    loaded.map_err(|e| e.to_string())
}

/// Loads an SFZ file. Slow. One that is still in use somewhere is not loaded again.
fn load_sfz(path: &Path) -> Result<LoadedInstrument, InstrumentError> {
    let name = path.file_stem().unwrap_or_default().to_string_lossy();
    let place = path.canonicalize().unwrap_or_else(|_| path.to_owned());
    // One that was changed is read again.
    let changed = std::fs::metadata(path).and_then(|m| m.modified()).ok();
    shared((place, changed), || {
        let shown = path.display().to_string();
        let text = read_file(path, MAX_TEXT).ok_or(InstrumentError::NoFile(shown))?;
        let folder = path.parent().unwrap_or(Path::new(""));
        load(&name, &text, &|file, most| {
            read_file(&find(folder, file)?, most)
        })
    })
}

/// Loads an instrument that is part of Soundify.
fn load_built_in(id: &str) -> Result<LoadedInstrument, InstrumentError> {
    let (name, files) = built_in(id).ok_or(InstrumentError::Unknown)?;
    shared((PathBuf::from(format!("built-in:{id}")), None), || {
        let text = files.get("instrument.sfz").copied().unwrap_or_default();
        load(name, text, &|file, _| files.get(file).map(|f| f.to_vec()))
    })
}

/// Loads an instrument of the list that was downloaded before.
fn load_from_catalog(id: &str) -> Result<LoadedInstrument, InstrumentError> {
    let (name, path) = catalog_file(id).ok_or(InstrumentError::Unknown)?;
    let path = path.filter(|p| p.is_file());
    let mut loaded = load_sfz(&path.ok_or(InstrumentError::NotDownloaded)?)?;
    loaded.name = name.to_owned();
    Ok(loaded)
}

/// Instruments in use, so that several oscillators and plugins share the memory.
type InUse = HashMap<Key, Arc<Mutex<Entry>>>;
/// Its place and when it was changed last.
type Key = (PathBuf, Option<SystemTime>);
/// Name, sound and number of missing recordings. Locked while it is being loaded, so that
/// others wait instead of loading it too.
type Entry = Option<(String, Weak<Multisample>, usize)>;
static IN_USE: Mutex<Option<InUse>> = Mutex::new(None);

fn shared(
    key: Key,
    load: impl FnOnce() -> Result<LoadedInstrument, InstrumentError>,
) -> Result<LoadedInstrument, InstrumentError> {
    let entry = {
        let mut all = IN_USE.lock().unwrap_or_else(PoisonError::into_inner);
        let all = all.get_or_insert_default();
        // One that is locked is being loaded.
        all.retain(|_, entry| {
            let used = |e: &Entry| e.as_ref().is_some_and(|e| e.1.strong_count() > 0);
            Arc::strong_count(entry) > 1 || entry.try_lock().map_or(true, |e| used(&e))
        });
        all.entry(key).or_default().clone()
    };
    let mut entry = entry.lock().unwrap_or_else(PoisonError::into_inner);
    // Recordings that were missing may be there now.
    if let Some((name, playable, 0)) = &*entry {
        if let Some(playable) = playable.upgrade() {
            return Ok(LoadedInstrument {
                name: name.clone(),
                playable,
                missing: 0,
            });
        }
    }
    let loaded = load()?;
    let playable = Arc::downgrade(&loaded.playable);
    *entry = Some((loaded.name.clone(), playable, loaded.missing));
    Ok(loaded)
}

/// Whether a path of Windows begins with the letter of a drive. All others can lead to another
/// computer (`\\server\folder`, `\??\UNC\server`) or a device: a sound from a stranger can name
/// one, and Windows would log in there by itself.
fn has_drive(path: &str) -> bool {
    matches!(path.as_bytes(), [letter, b':', b'\\' | b'/', ..] if letter.is_ascii_alphabetic())
}

fn read_file(path: &Path, most: u64) -> Option<Vec<u8>> {
    read_within(path, most).ok()?
}

/// The file `name` inside of `folder` or beside it: many instruments keep their recordings in
/// `../Samples`. Files further away are refused, because an instrument from the internet must
/// not read just anything. Many come from systems that do not tell capitals apart.
fn find(folder: &Path, name: &str) -> Option<PathBuf> {
    let mut place = folder.to_owned();
    // Folders entered, and whether the way went out of `folder`.
    let (mut entered, mut outside) = (0, false);
    let parts = name.split(['/', '\\']);
    for part in parts.filter(|p| !p.is_empty() && *p != ".") {
        if part == ".." {
            if entered > 0 {
                // Back to where the name was found, also if it is a link.
                entered -= 1;
                place.pop();
            } else if outside {
                return None;
            } else {
                outside = true;
                place.push(part);
            }
            continue;
        }
        // The name of a drive would lead away from the folder.
        if cfg!(windows) && part.contains(':') {
            return None;
        }
        entered += 1;
        let next = place.join(part);
        if next.exists() {
            place = next;
            continue;
        }
        let same = |e: &std::fs::DirEntry| {
            e.file_name().to_string_lossy().to_lowercase() == part.to_lowercase()
        };
        let found = std::fs::read_dir(&place).ok()?.flatten().find(same)?;
        place = found.path();
    }
    place.is_file().then_some(place)
}

type Files<'a> = &'a (dyn Fn(&str, u64) -> Option<Vec<u8>> + Sync);

fn load(name: &str, text: &[u8], files: Files) -> Result<LoadedInstrument, InstrumentError> {
    let include = |name: &str| {
        let bytes = files(name, MAX_TEXT)?;
        Some(String::from_utf8_lossy(&bytes).into_owned())
    };
    let regions = parse_sfz(&String::from_utf8_lossy(text), &include);
    // Every recording once, although several zones may play it.
    let mut wanted: Vec<Wanted> = Vec::new();
    let mut places = HashMap::new();
    let mut zones = Vec::new();
    for region in regions {
        let Region {
            sample,
            mut zone,
            looped,
        } = region;
        let place = *places.entry((sample.clone(), looped)).or_insert_with(|| {
            wanted.push(Wanted {
                sample,
                looped,
                fastest: 0.0,
            });
            wanted.len() - 1
        });
        // For the highest rate that is common; the exact one is known only with the file.
        let fastest = &mut wanted[place].fastest;
        *fastest = fastest.max(zone.fastest(1.0));
        zone.recording = place;
        zones.push(zone);
    }
    let example = wanted.first().ok_or(InstrumentError::Empty)?.sample.clone();
    let read = read_all(&wanted, files)?;
    let missing = read.iter().filter(|r| r.is_none()).count();
    if missing == wanted.len() {
        return Err(InstrumentError::NoRecordings(example));
    }
    let silence = || Recording::new(&[], 48_000.0, None, 1.0);
    let recordings = read
        .into_iter()
        .map(|r| r.unwrap_or_else(silence))
        .collect();
    Ok(LoadedInstrument {
        name: name.to_owned(),
        playable: Arc::new(Multisample::new(recordings, zones)),
        missing,
    })
}

struct Wanted {
    sample: String,
    looped: Loop,
    /// How many times faster it is played at most, for one sample per second.
    fastest: f32,
}

/// Reads all recordings, on several threads. None for those that cannot be read.
fn read_all(wanted: &[Wanted], files: Files) -> Result<Vec<Option<Recording>>, InstrumentError> {
    let (next, size) = (AtomicUsize::new(0), AtomicUsize::new(0));
    let done = Mutex::new(Vec::new());
    let large = Mutex::new(());
    let full = || size.load(Ordering::Relaxed) > MAX_BYTES;
    let threads = std::thread::available_parallelism().map_or(2, |n| n.get().clamp(1, 8));
    let work = || {
        while !full() {
            let i = next.fetch_add(1, Ordering::Relaxed);
            let Some(wanted) = wanted.get(i) else { return };
            let mut alone = None;
            let bytes = files(&wanted.sample, LARGE_FILE).or_else(|| {
                alone = Some(large.lock().unwrap_or_else(PoisonError::into_inner));
                (!full()).then(|| files(&wanted.sample, MAX_FILE))?
            });
            let sound = bytes.and_then(|b| parse_recording("", &b, MAX_SECONDS).ok());
            let recording = sound.map(|s| prepare(&s, wanted));
            let bytes = recording.as_ref().map_or(0, Recording::size);
            size.fetch_add(bytes, Ordering::Relaxed);
            drop(alone);
            let mut done = done.lock().unwrap_or_else(PoisonError::into_inner);
            done.push((i, recording));
        }
    };
    std::thread::scope(|scope| {
        for _ in 0..threads.min(wanted.len()) {
            scope.spawn(work);
        }
    });
    if full() {
        return Err(InstrumentError::TooLarge);
    }
    let mut done = done.into_inner().unwrap_or_else(PoisonError::into_inner);
    done.sort_by_key(|(i, _)| *i);
    Ok(done.into_iter().map(|(_, r)| r).collect())
}

fn prepare(sound: &WavRecording, wanted: &Wanted) -> Recording {
    let len = sound.frames.len();
    let looped = match wanted.looped {
        Loop::Off => None,
        Loop::AsNoted => sound.looped,
        Loop::At(from, to) => {
            let noted = sound.looped.unwrap_or([0, len]);
            Some([from.unwrap_or(noted[0]), to.unwrap_or(noted[1]).min(len)])
        }
    };
    let fastest = wanted.fastest * sound.rate as f32;
    Recording::new(&sound.frames, sound.rate as f32, looped, fastest)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wav::write;

    #[test]
    fn paths_to_other_computers_are_recognised() {
        for other in [
            r"\\evil\a.sfz",
            "//evil/a.sfz",
            r"\\?\UNC\evil\a",
            r"\??\UNC\evil\a",
            r"\\.\COM1",
            r"\a",
            "a.sfz",
            "C:",
            "ä:\\a",
            "",
        ] {
            assert!(!has_drive(other), "{other}");
        }
        for own in [r"C:\a.sfz", r"Z:\Music\a.sfz", "d:/a.sfz"] {
            assert!(has_drive(own), "{own}");
        }
    }

    #[test]
    fn an_instrument_is_loaded_with_its_recordings_and_shared() {
        let folder = std::env::temp_dir().join(format!("soundify-sfz-{}", std::process::id()));
        std::fs::create_dir_all(folder.join("Samples")).unwrap();
        let tone = |i: usize| (i as f32 * 0.05).sin();
        write(
            &folder.join("Samples/Low.wav"),
            44_100,
            1,
            (0..5_000).map(tone),
        )
        .unwrap();
        let path = folder.join("My Piano.sfz");
        let text = "<region> sample=samples\\low.WAV key=40 <region> sample=gone.wav key=41\n\
                    <region> sample=samples\\low.WAV key=42";
        std::fs::write(&path, text).unwrap();
        let loaded = load_sfz(&path).unwrap();
        assert_eq!((loaded.name.as_str(), loaded.missing), ("My Piano", 1));
        // The one that is missing plays nothing.
        assert_eq!(loaded.playable.zone_count(), 2);
        assert_eq!(loaded.playable.keys(), Some(40..=42));
        // Not again if everything was there.
        std::fs::copy(folder.join("Samples/Low.wav"), folder.join("gone.wav")).unwrap();
        let loaded = load_sfz(&path).unwrap();
        assert_eq!((loaded.missing, loaded.playable.zone_count()), (0, 3));
        let again = load_sfz(&path).unwrap();
        assert!(Arc::ptr_eq(&loaded.playable, &again.playable));

        std::fs::write(folder.join("b.sfz"), "<region> sample=none.wav").unwrap();
        let error = load_sfz(&folder.join("b.sfz")).unwrap_err();
        assert_eq!(error, InstrumentError::NoRecordings("none.wav".into()));
        std::fs::write(folder.join("c.sfz"), [0xff, 0x00, 0x3c]).unwrap();
        assert_eq!(
            load_sfz(&folder.join("c.sfz")).unwrap_err(),
            InstrumentError::Empty
        );
        let gone = load_sfz(&folder.join("d.sfz"));
        assert!(matches!(gone, Err(InstrumentError::NoFile(_))));
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn recordings_are_found_beside_the_folder_but_not_further_away() {
        let all = std::env::temp_dir().join(format!("soundify-find-{}", std::process::id()));
        let folder = all.join("Library/Programs");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::create_dir_all(all.join("Library/Samples")).unwrap();
        for file in ["Library/Programs/a.wav", "Library/Samples/b.wav", "far.wav"] {
            std::fs::write(all.join(file), "x").unwrap();
        }
        let far = all.join("far.wav").display().to_string();
        let found = |name: &str| find(&folder, name).is_some();
        for name in ["a.wav", "/A.WAV", "../Samples/b.wav", "..\\samples\\B.wav"] {
            assert!(found(name), "{name}");
        }
        for name in [
            "../../far.wav",
            "..\\..\\far.wav",
            "../Samples/../../far.wav",
            "../Samples",
            &far,
        ] {
            assert!(!found(name), "{name}");
        }
        #[cfg(unix)]
        {
            std::fs::create_dir_all(all.join("Disk/Deep")).unwrap();
            std::fs::write(all.join("Disk/Deep/c.wav"), "x").unwrap();
            std::os::unix::fs::symlink(all.join("Disk/Deep"), folder.join("Link")).unwrap();
            assert!(found("Link/c.wav"));
            assert!(!found("Link/../../far.wav") && !found("../Programs/Link/../../far.wav"));
        }
        std::fs::remove_dir_all(&all).unwrap();
    }

    #[test]
    fn every_built_in_instrument_can_be_played() {
        for (id, name) in crate::catalog::BUILT_IN {
            let loaded = load_built_in(id).unwrap();
            assert_eq!((loaded.name.as_str(), loaded.missing), (name, 0));
            assert!(loaded.playable.zone_count() > 5);
        }
        assert!(matches!(load_built_in("?"), Err(InstrumentError::Unknown)));
    }
}
