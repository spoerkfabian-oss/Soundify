//! Instruments that come with Soundify and those that the app can download: all from the
//! Versilian Community Sample Library, which is in the public domain (CC0).

use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;

use crate::sfz::parse_sfz;

/// Names in saved sounds and names for people. Never change the first ones.
pub const BUILT_IN: [(&str, &str); 3] = [
    ("xylophone", "Xylophone"),
    ("balafon", "Balafon"),
    ("darbuka", "Darbuka"),
];

const PACKS: [&[u8]; BUILT_IN.len()] = [
    include_bytes!("../instruments/xylophone.pack"),
    include_bytes!("../instruments/balafon.pack"),
    include_bytes!("../instruments/darbuka.pack"),
];

/// An instrument that can be downloaded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CatalogEntry {
    /// Name in saved sounds and of its folder. Never change it.
    pub id: &'static str,
    /// Name for people.
    pub name: &'static str,
    /// What kind of instrument it is.
    pub group: &'static str,
    /// Size of the download.
    pub megabytes: u32,
    /// Its SFZ file in the library, without the ending.
    source: &'static str,
}

const fn entry(
    id: &'static str,
    name: &'static str,
    group: &'static str,
    megabytes: u32,
    source: &'static str,
) -> CatalogEntry {
    CatalogEntry {
        id,
        name,
        group,
        megabytes,
        source,
    }
}

/// All instruments that can be downloaded.
#[rustfmt::skip]
pub const CATALOG: [CatalogEntry; 24] = [
    entry("upright-piano", "Upright Piano", "Keys", 234, "Chordophones/Zithers/Upright Piano, Yamaha"),
    entry("harpsichord", "Harpsichord", "Keys", 63, "Chordophones/Zithers/Harpsichord, Italian"),
    entry("fm-piano", "FM Piano", "Keys", 68, "Electrophones/TX81Z - FM Piano"),
    entry("clavi-synth", "Clavi Synth", "Keys", 31, "Electrophones/TX81Z - Clavisynth"),
    entry("pipe-organ", "Pipe Organ", "Keys", 45, "Aerophones/Edge-blown Aerophones/Pipe Organ - Loud"),
    entry("pipe-organ-soft", "Pipe Organ Soft", "Keys", 45, "Aerophones/Edge-blown Aerophones/Pipe Organ - Quiet"),
    entry("concert-harp", "Concert Harp", "Plucked", 77, "Chordophones/Composite Chordophones/Concert Harp"),
    entry("folk-harp", "Folk Harp", "Plucked", 83, "Chordophones/Composite Chordophones/Folk Harp"),
    entry("strumstick", "Strumstick", "Plucked", 90, "Chordophones/Composite Chordophones/Strumstick"),
    entry("dan-tranh", "Dan Tranh", "Plucked", 35, "Chordophones/Zithers/Dan Tranh - Normal"),
    entry("kalimba", "Kalimba", "Plucked", 24, "Idiophones/Plucked Idiophones/Kalimba, Tanzania"),
    entry("recorder", "Recorder", "Wind", 29, "Aerophones/Edge-blown Aerophones/Baroque Alto Recorder - Sustain"),
    entry("ocarina", "Ocarina", "Wind", 18, "Aerophones/Edge-blown Aerophones/Ocarina, Typical - Sus"),
    entry("tenor-sax", "Tenor Saxophone", "Wind", 34, "Aerophones/Reed Aerophones/Tenor Saxophone - Vibrato"),
    entry("harmonica", "Harmonica", "Wind", 8, "Aerophones/Free Aerophones/Harmonica-Hohner-Super64 - Normal"),
    entry("marimba", "Marimba", "Mallets", 32, "Idiophones/Struck Idiophones/Marimba"),
    entry("vibraphone", "Vibraphone", "Mallets", 42, "Idiophones/Struck Idiophones/Vibraphone - Soft Mallets"),
    entry("glockenspiel", "Glockenspiel", "Mallets", 17, "Idiophones/Struck Idiophones/Glockenspiel"),
    entry("tubular-bells", "Tubular Bells", "Mallets", 66, "Idiophones/Struck Idiophones/Tubular Bells 1"),
    entry("hand-chimes", "Hand Chimes", "Mallets", 43, "Idiophones/Struck Idiophones/Hand Chimes"),
    entry("wine-glasses", "Wine Glasses", "Mallets", 9, "Idiophones/Friction Idiophones/Wine Glasses - Slow"),
    entry("timpani", "Timpani", "Drums", 43, "Membranophones/Struck Membranophones/Timpani 1 - Hit"),
    entry("conga", "Conga", "Drums", 5, "Membranophones/Struck Membranophones/Conga"),
    entry("bongos", "Bongos", "Drums", 7, "Membranophones/Struck Membranophones/Bongos"),
];

/// One state of the library for ever: what is downloaded never changes.
const LIBRARY: &str = "https://raw.githubusercontent.com/sgossner/VCSL/\
                       dfcf4a4918771eee884b96ad4493de82ef84daf6/";

/// Name of the SFZ file in the folder of a downloaded instrument.
pub const SFZ_NAME: &str = "instrument.sfz";

impl CatalogEntry {
    /// Address of its SFZ file.
    pub fn sfz_url(&self) -> String {
        format!("{LIBRARY}{}.sfz", escaped(self.source))
    }

    /// The recordings that its SFZ text names: path inside its folder, and address.
    pub fn recordings(&self, sfz: &str) -> Vec<(String, String)> {
        let folder = self
            .source
            .rsplit_once('/')
            .map_or("", |(folder, _)| folder);
        let regions = parse_sfz(sfz, &|_| None);
        let names: BTreeSet<String> = regions.into_iter().map(|r| r.sample).collect();
        let safe = |name: &String| {
            let mut parts = name.split('/');
            parts.all(|p| !p.is_empty() && p != "." && p != ".." && !p.contains([':', '\\']))
        };
        let address = |name: &str| escaped(&format!("{folder}/{name}"));
        names
            .into_iter()
            .filter(safe)
            .map(|name| (name.clone(), format!("{LIBRARY}{}", address(&name))))
            .collect()
    }

    /// Whether it is on this computer.
    pub fn is_here(&self) -> bool {
        instruments_folder().is_some_and(|f| f.join(self.id).join(SFZ_NAME).is_file())
    }
}

/// A download as it goes on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Download {
    /// Bytes so far.
    Running(u64),
    /// Why it stopped; for people.
    Failed(String),
}

/// Fetches instruments of the list. The app can, the plugin leaves it to the app.
pub trait Downloads: Send + Sync {
    /// Begins, unless it is running already.
    fn start(&self, entry: &'static CatalogEntry);
    /// Stops it, or forgets that it failed.
    fn stop(&self, entry: &CatalogEntry);
    /// How far it is, or none if it is done or never began.
    fn state(&self, entry: &CatalogEntry) -> Option<Download>;
}

fn escaped(path: &str) -> String {
    let mut out = String::new();
    for byte in path.bytes() {
        match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'/' | b'-' | b'_' | b'.' | b'~' => {
                out.push(char::from(byte));
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// Where downloaded instruments are kept, one folder each. It may not exist yet.
pub fn instruments_folder() -> Option<PathBuf> {
    let folder = |name| {
        let path = std::env::var_os(name).map(PathBuf::from);
        path.filter(|p| p.is_absolute())
    };
    let base = if cfg!(windows) {
        folder("LOCALAPPDATA").map(|b| b.join("Soundify"))
    } else {
        let data = folder("XDG_DATA_HOME");
        let data = data.or_else(|| folder("HOME").map(|home| home.join(".local/share")));
        data.map(|b| b.join("soundify"))
    };
    base.map(|b| b.join("Instruments"))
}

/// Name and place of an instrument of the list.
pub(crate) fn catalog_file(id: &str) -> Option<(&'static str, Option<PathBuf>)> {
    let entry = CATALOG.iter().find(|e| e.id == id)?;
    let place = instruments_folder().map(|f| f.join(entry.id).join(SFZ_NAME));
    Some((entry.name, place))
}

/// Name and files of a built-in instrument.
pub(crate) fn built_in(id: &str) -> Option<(&'static str, HashMap<&'static str, &'static [u8]>)> {
    let place = BUILT_IN.iter().position(|(i, _)| *i == id)?;
    Some((BUILT_IN[place].1, unpack(PACKS[place])))
}

/// Files in one: a line with length and name before each.
fn unpack(mut pack: &[u8]) -> HashMap<&str, &[u8]> {
    let mut files = HashMap::new();
    while let Some(line) = pack.iter().position(|b| *b == b'\n') {
        let header = std::str::from_utf8(&pack[..line]).ok();
        let Some((len, name)) = header.and_then(|h| h.split_once(' ')) else {
            break;
        };
        let rest = &pack[line + 1..];
        let Some(content) = len.parse().ok().and_then(|len| rest.get(..len)) else {
            break;
        };
        files.insert(name, content);
        pack = &rest[content.len()..];
    }
    files
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_unique_and_addresses_escaped() {
        let ids: BTreeSet<_> = CATALOG.iter().map(|e| e.id).collect();
        assert_eq!(ids.len(), CATALOG.len());
        let piano = &CATALOG[0];
        assert!(piano
            .sfz_url()
            .ends_with("/Upright%20Piano%2C%20Yamaha.sfz"));
        let text = "<region> sample=A/F#1.wav <region> sample=A/F#1.wav\n\
                    <region> sample=../b.wav <region> sample=/c.wav <region> sample=C:\\d.wav";
        let found = piano.recordings(text);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].0, "A/F#1.wav");
        assert!(found[0].1.ends_with("/Chordophones/Zithers/A/F%231.wav"));
    }

    #[test]
    fn packs_are_unpacked_and_damaged_ones_do_no_harm() {
        let files = unpack(b"3 a b\nxyz0 c\n");
        assert_eq!((files["a b"], files["c"]), (&b"xyz"[..], &b""[..]));
        for bad in [
            &b"9 a\nxyz"[..],
            b"x\n",
            b"-1 a\n",
            b"99999999999999999999 a\n",
            b"\n",
        ] {
            assert!(unpack(bad).is_empty());
        }
    }
}
