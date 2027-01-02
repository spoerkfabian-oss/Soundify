//! Reading SFZ files: text that says which recording of an instrument is played when. Files
//! come from anywhere, so nothing in them is trusted.

use std::collections::{BTreeSet, HashMap};

use soundify_dsp::{Zone, MAX_ZONES};

/// Files that include others, one inside the other.
const MAX_DEPTH: usize = 8;
/// Text with everything included and replaced.
const MAX_TEXT: usize = 16_000_000;
/// Files that are included in all: one that includes itself twice would never end.
const MAX_INCLUDES: usize = 500;
/// Characters that a defined name can stand for.
const MAX_VALUE: usize = 1_000;
/// Characters that defined names can add to a line.
const MAX_GROWTH: usize = 100_000;
/// Opcodes of one header. There are far fewer different ones.
const MAX_OPCODES: usize = 300;
/// Large libraries define some hundred names.
const MAX_DEFINES: usize = 10_000;
/// Longest name that can be defined.
const MAX_NAME: usize = 100;
/// How often a name is looked up, all in all: a few seconds. Real files need far less.
const MAX_LOOKUPS: usize = 100_000_000;
/// Values can contain names, and these again.
const MAX_NESTED: usize = 8;

/// A zone and the recording it plays.
#[derive(Debug, Clone, PartialEq)]
pub struct Region {
    /// Path of the recording as written, with `/` between folders.
    pub sample: String,
    /// Its `recording` still has to be filled in.
    pub zone: Zone,
    /// First and last (not included) sample of the loop. Without one, whether a loop noted in
    /// the recording is to be used.
    pub looped: Loop,
}

/// Whether and where a recording is repeated.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Loop {
    /// As the recording itself says.
    AsNoted,
    /// Never.
    Off,
    /// From the first sample to the last (not included). A missing one is taken from the
    /// recording.
    At(Option<usize>, Option<usize>),
}

type Opcodes = HashMap<String, String>;

/// Reads an SFZ text. `include` returns the text of another file.
pub fn parse_sfz(text: &str, include: &dyn Fn(&str) -> Option<String>) -> Vec<Region> {
    let mut reader = Reader {
        include,
        defines: HashMap::new(),
        lengths: BTreeSet::new(),
        lookups: 0,
        used: 0,
        includes: 0,
        out: Vec::new(),
    };
    reader.read(text, 0);
    regions(&reader.out)
}

/// `<header>` with its opcodes.
type Section = (String, Vec<(String, String)>);

struct Reader<'a> {
    include: &'a dyn Fn(&str) -> Option<String>,
    /// Names with `$` and what they stand for.
    defines: HashMap<String, String>,
    /// How long these names are.
    lengths: BTreeSet<usize>,
    lookups: usize,
    /// Characters read so far, of all files.
    used: usize,
    includes: usize,
    out: Vec<Section>,
}

impl Reader<'_> {
    fn read(&mut self, text: &str, depth: usize) {
        self.used += text.len();
        let text = without_comments(text);
        for line in text.lines() {
            let line = line.trim();
            if let Some(rest) = line.strip_prefix("#include") {
                let name = rest.trim().trim_matches('"').replace('\\', "/");
                self.includes += 1;
                if depth < MAX_DEPTH && self.includes <= MAX_INCLUDES && self.used < MAX_TEXT {
                    let name = self.replaced(&name);
                    if let Some(text) = (self.include)(&name) {
                        self.read(&text, depth + 1);
                    }
                }
                continue;
            }
            if let Some(rest) = line.strip_prefix("#define") {
                let mut words = rest.split_whitespace();
                if let (Some(name), Some(value)) = (words.next(), words.next()) {
                    let fits = name.starts_with('$')
                        && (2..=MAX_NAME).contains(&name.len())
                        && value.len() <= MAX_VALUE;
                    let room = self.defines.len() < MAX_DEFINES || self.defines.contains_key(name);
                    if fits && room {
                        self.lengths.insert(name.len());
                        self.defines.insert(name.to_owned(), value.to_owned());
                    }
                }
                continue;
            }
            let line = self.replaced(line);
            self.used += line.len() + 1;
            if self.used > MAX_TEXT {
                return;
            }
            self.line(&line);
        }
    }

    /// The line with values instead of names.
    fn replaced(&mut self, line: &str) -> String {
        let mut out = String::with_capacity(line.len());
        self.replace(line, 0, line.len() + MAX_GROWTH, &mut out);
        out
    }

    /// Adds `text` to `out`, and stops to replace when that has `most` letters.
    fn replace(&mut self, text: &str, depth: usize, most: usize, out: &mut String) {
        let mut rest = text;
        while let Some(at) = rest.find('$') {
            let (before, name) = rest.split_at(at);
            out.push_str(before);
            let known = (depth < MAX_NESTED && out.len() < most)
                .then(|| self.longest(name))
                .flatten();
            if let Some((len, value)) = known {
                self.replace(&value, depth + 1, most, out);
                rest = &name[len..];
            } else {
                out.push('$');
                rest = &name[1..];
            }
        }
        out.push_str(rest);
    }

    /// The longest defined name that `text` begins with: its length and its value.
    fn longest(&mut self, text: &str) -> Option<(usize, String)> {
        for len in self.lengths.iter().rev() {
            self.lookups += 1;
            if self.lookups > MAX_LOOKUPS {
                return None;
            }
            let value = text.get(..*len).and_then(|name| self.defines.get(name));
            if let Some(value) = value {
                return Some((*len, value.clone()));
            }
        }
        None
    }

    fn line(&mut self, mut line: &str) {
        loop {
            line = line.trim_start();
            if let Some(rest) = line.strip_prefix('<') {
                let Some((header, rest)) = rest.split_once('>') else {
                    return;
                };
                if self.out.len() < 4 * MAX_ZONES {
                    self.out
                        .push((header.trim().to_ascii_lowercase(), Vec::new()));
                }
                line = rest;
                continue;
            }
            let Some((name, rest)) = line.split_once('=') else {
                return;
            };
            // Stray words in front of the name mean nothing.
            let name = name.split_whitespace().last().unwrap_or_default();
            let end = value_end(rest);
            if let Some((_, opcodes)) = self.out.last_mut() {
                let value = rest[..end].trim();
                // Regions copy them from above, so long ones would add up.
                let fits = name.len() <= MAX_VALUE && value.len() <= MAX_VALUE;
                if opcodes.len() < MAX_OPCODES && fits {
                    opcodes.push((name.to_ascii_lowercase(), value.to_owned()));
                }
            }
            line = &rest[end..];
        }
    }
}

/// Where a value ends: before the next `name=` or `<header>`. Values can contain spaces, above
/// all file names.
fn value_end(text: &str) -> usize {
    let mut word = None;
    let mut after_space = false;
    for (i, c) in text.char_indices() {
        match c {
            '<' if after_space || i == 0 => return i,
            '=' => {
                if let Some(start) = word {
                    return start;
                }
            }
            c if c.is_whitespace() => after_space = true,
            c => {
                let part_of_name = c.is_ascii_alphanumeric() || c == '_';
                if after_space {
                    word = part_of_name.then_some(i);
                } else if !part_of_name {
                    word = None;
                }
                after_space = false;
            }
        }
    }
    text.len()
}

/// Without `// to the end of the line` and `/* anything */`. What begins first counts.
fn without_comments(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(slash) = rest.find('/') {
        let (before, comment) = rest.split_at(slash);
        out.push_str(before);
        rest = if comment.starts_with("//") {
            comment.find('\n').map_or("", |end| &comment[end..])
        } else if let Some(inside) = comment.strip_prefix("/*") {
            inside.split_once("*/").map_or("", |(_, after)| after)
        } else {
            out.push('/');
            &comment[1..]
        };
    }
    out.push_str(rest);
    out
}

/// Puts what headers say together with what those above them say.
fn regions(sections: &[Section]) -> Vec<Region> {
    let of_control = sections.iter().filter(|(header, _)| header == "control");
    let control: Opcodes = of_control.flat_map(|(_, o)| o.iter().cloned()).collect();
    // Keys that choose a way of playing: the one that is chosen at the start.
    let (mut chosen, mut lowest) = (None, None);
    each_region(sections, |o, _| {
        let named = |name: &str| o.get(name).and_then(|v| key(v));
        chosen = chosen.or(named("sw_default"));
        lowest = named("sw_last").into_iter().chain(lowest).min();
        true
    });
    let switch = chosen.or(lowest);
    let mut out = Vec::new();
    each_region(sections, |o, folder| {
        out.extend(region(o, folder, &control, switch));
        out.len() < MAX_ZONES
    });
    out
}

/// Calls `take` with all opcodes of every region and the folder of its recording, until it
/// returns false. One after the other: all at once could need any amount of memory.
fn each_region(sections: &[Section], mut take: impl FnMut(&Opcodes, &str) -> bool) {
    let mut folder = String::new();
    let mut levels: [Opcodes; 3] = Default::default();
    for (header, opcodes) in sections {
        let level = match header.as_str() {
            "control" => {
                let named = opcodes.iter().rfind(|(name, _)| name == "default_path");
                folder = named.map_or(folder, |(_, value)| value.clone());
                continue;
            }
            "global" => 0,
            "master" => 1,
            "group" => 2,
            "region" => 3,
            _ => continue,
        };
        for below in levels.iter_mut().skip(level) {
            below.clear();
        }
        if let Some(level) = levels.get_mut(level) {
            level.extend(opcodes.iter().cloned());
            continue;
        }
        let mut all = Opcodes::new();
        for above in &levels {
            all.extend(above.iter().map(|(k, v)| (k.clone(), v.clone())));
        }
        all.extend(opcodes.iter().cloned());
        if !take(&all, &folder) {
            return;
        }
    }
}

/// A key as a number or a name like `c#4`.
fn key(text: &str) -> Option<i32> {
    let text = text.trim();
    if let Ok(number) = text.parse::<i32>() {
        return Some(number);
    }
    let mut letters = text.chars();
    let step = match letters.next()?.to_ascii_lowercase() {
        'c' => 0,
        'd' => 2,
        'e' => 4,
        'f' => 5,
        'g' => 7,
        'a' => 9,
        'b' => 11,
        _ => return None,
    };
    let rest = letters.as_str();
    let (sign, rest) = match rest.chars().next()? {
        '#' | '♯' => (1, rest.trim_start_matches(['#', '♯'])),
        'b' | '♭' => (-1, rest.trim_start_matches(['b', '♭'])),
        _ => (0, rest),
    };
    let octave: i32 = rest.parse().ok()?;
    Some(octave.checked_add(1)?.checked_mul(12)? + step + sign)
}

fn region(o: &Opcodes, folder: &str, control: &Opcodes, switch: Option<i32>) -> Option<Region> {
    let text = |name: &str| o.get(name).map(String::as_str);
    let number = |name: &str| {
        let number = text(name)?.trim().parse::<f32>().ok()?;
        number.is_finite().then_some(number)
    };
    let sample = text("sample").filter(|s| !s.is_empty() && !s.starts_with('*'))?;
    // Only what sounds when a key goes down.
    if !matches!(text("trigger"), None | Some("attack" | "first")) {
        return None;
    }
    if o.keys()
        .any(|k| k.starts_with("on_locc") || k == "sw_down" || k == "sw_previous")
    {
        return None;
    }
    if let Some(needed) = text("sw_last").and_then(key) {
        if Some(needed) != switch {
            return None;
        }
    }
    if !controllers_fit(o, control) || number("end").is_some_and(|e| e < 0.0) {
        return None;
    }
    let shift = |c: &Opcodes| {
        let number = |name: &str| c.get(name).and_then(|v| v.trim().parse::<i32>().ok());
        let octaves = number("octave_offset").unwrap_or(0).clamp(-10, 10);
        number("note_offset").unwrap_or(0).clamp(-127, 127) + 12 * octaves
    };
    let shift = shift(control);
    let one = text("key").and_then(key);
    let at = |name: &str| text(name).and_then(key).or(one);
    let low = at("lokey").unwrap_or(0 - shift).saturating_add(shift);
    let high = at("hikey").unwrap_or(127 - shift).saturating_add(shift);
    if low > high || high < 0 || low > 127 {
        return None;
    }
    let root = at("pitch_keycenter").unwrap_or(60).saturating_add(shift);
    let velocity = |name: &str, other: f32| number(name).unwrap_or(other).clamp(0.0, 127.0) as u8;
    let velocities = velocity("lovel", 0.0)..=velocity("hivel", 127.0);
    if velocities.is_empty() {
        return None;
    }
    let fade = |from: &str, to: &str| match (number(from), number(to)) {
        (None, None) => None,
        (from, to) => Some([from.unwrap_or(0.0), to.unwrap_or(127.0)]),
    };
    let count = |name: &str| number(name).unwrap_or(1.0).clamp(1.0, 1.0e4) as u32;
    let decibels = number("volume").unwrap_or(0.0) + number("group_volume").unwrap_or(0.0);
    let gain = 10.0_f32.powf(decibels.clamp(-144.0, 48.0) / 20.0);
    let gain = gain * (number("amplitude").unwrap_or(100.0) / 100.0).clamp(0.0, 10.0);
    let pan = (number("pan").unwrap_or(0.0) / 100.0).clamp(-1.0, 1.0);
    let place = |name: &str| number(name).map(|n| n.max(0.0) as usize);
    let tune = number("tune").or(number("pitch")).unwrap_or(0.0) / 100.0;
    Some(Region {
        sample: format!("{folder}{sample}").replace('\\', "/"),
        zone: Zone {
            recording: 0,
            keys: low.clamp(0, 127) as u8..=high.clamp(0, 127) as u8,
            velocities,
            fade_in: fade("xfin_lovel", "xfin_hivel"),
            fade_out: fade("xfout_lovel", "xfout_hivel"),
            turns: [count("seq_length"), count("seq_position") - 1],
            random: [
                number("lorand").unwrap_or(0.0),
                number("hirand").unwrap_or(1.0),
            ],
            root: root as f32,
            tune: tune + number("transpose").unwrap_or(0.0),
            tracking: number("pitch_keytrack").unwrap_or(100.0) / 100.0,
            gains: [gain * (1.0 - pan).min(1.0), gain * (1.0 + pan).min(1.0)],
            start: place("offset").unwrap_or(0),
            end: place("end").map_or(usize::MAX, |e| e.saturating_add(1)),
        },
        looped: match text("loop_mode").or(text("loopmode")) {
            Some("no_loop" | "one_shot") => Loop::Off,
            mode => {
                let from = place("loop_start").or(place("loopstart"));
                let to = place("loop_end").or(place("loopend"));
                match (mode, from, to) {
                    (None, None, None) => Loop::AsNoted,
                    _ => Loop::At(from, to.map(|t| t.saturating_add(1))),
                }
            }
        },
    })
}

/// Zones can depend on pedals and wheels. Here these stand where the file puts them at first.
fn controllers_fit(o: &Opcodes, control: &Opcodes) -> bool {
    let stands = |number: &str| {
        let set = control.get(&format!("set_cc{number}"));
        set.and_then(|v| v.parse::<f32>().ok())
            .unwrap_or(match number {
                "7" => 100.0,
                "10" => 64.0,
                "11" => 127.0,
                _ => 0.0,
            })
    };
    o.iter().all(|(name, value)| {
        let Ok(value) = value.trim().parse::<f32>() else {
            return true;
        };
        if let Some(number) = name.strip_prefix("locc") {
            stands(number) >= value
        } else if let Some(number) = name.strip_prefix("hicc") {
            stands(number) <= value
        } else {
            true
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> Vec<Region> {
        parse_sfz(text, &|_| None)
    }

    #[test]
    fn headers_pass_on_what_they_say() {
        let regions = read(
            "// a piano\n<control> default_path=Samples\\\n\
             <global> volume=-6 lovel=10\n<group> hivel=80 key=60 // middle\n\
             <region> sample=My Piano C4.wav tune=50 <region>sample=b.wav key=c#5\n\
             <group>\n<region> /* off\n */ sample=c d.wav\nlokey=40 hikey=50 pitch_keycenter=45",
        );
        let names: Vec<_> = regions.iter().map(|r| r.sample.as_str()).collect();
        assert_eq!(
            names,
            [
                "Samples/My Piano C4.wav",
                "Samples/b.wav",
                "Samples/c d.wav"
            ]
        );
        let [a, b, c] = [&regions[0].zone, &regions[1].zone, &regions[2].zone];
        assert_eq!((a.keys.clone(), a.velocities.clone()), (60..=60, 10..=80));
        assert_eq!((a.root, a.tune), (60.0, 0.5));
        assert!((a.gains[0] - 0.501).abs() < 0.001);
        assert_eq!((b.keys.clone(), b.root), (73..=73, 73.0));
        assert_eq!((c.keys.clone(), c.velocities.clone()), (40..=50, 10..=127));
        assert_eq!(c.root, 45.0);
    }

    #[test]
    fn names_can_be_defined_and_files_included() {
        let include =
            |name: &str| (name == "more/b.sfz").then(|| "<region> sample=$KIT.wav".into());
        let text = "#define $K x\n#define $KIT drum\n#include \"more\\b.sfz\"\n#include \"none\"";
        let regions = parse_sfz(text, &include);
        assert_eq!(regions.len(), 1);
        assert_eq!(regions[0].sample, "drum.wav");
        // One that includes itself comes to an end.
        let itself = "#include \"a\"\n".repeat(20);
        assert!(parse_sfz(&itself, &|_| Some(itself.clone())).is_empty());
    }

    #[test]
    fn only_what_a_key_starts_is_kept() {
        let regions = read(
            "<region> sample=a.wav\n<region> sample=b.wav trigger=release\n\
             <region> sample=c.wav on_locc64=1 on_hicc64=127\n<region> sample=d.wav locc1=64\n\
             <region> sample=*sine\n<region> key=3\n<region> sample=e.wav end=-1\n\
             <region> sample=f.wav hicc64=63\n<region> sample=g.wav lokey=70 hikey=60",
        );
        let names: Vec<_> = regions.iter().map(|r| r.sample.as_str()).collect();
        assert_eq!(names, ["a.wav", "f.wav"]);
        // Of several ways of playing, the one of the start.
        let text = "<global> sw_default=c1\n<group> sw_last=24\n<region> sample=a.wav\n\
                    <group> sw_last=25\n<region> sample=b.wav";
        assert_eq!(read(text)[0].sample, "a.wav");
        assert_eq!(read(text).len(), 1);
        assert_eq!(read(&text.replace("sw_default=c1", "")).len(), 1);
    }

    #[test]
    fn loops_turns_and_chance_are_read() {
        let regions = read(
            "<region> sample=a loop_mode=loop_continuous loop_start=5 loop_end=9\n\
             <region> sample=a loop_mode=one_shot loop_start=5\n<region> sample=a\n\
             <region> sample=a seq_length=3 seq_position=2 lorand=0.2 hirand=0.6 pan=-100",
        );
        assert_eq!(regions[0].looped, Loop::At(Some(5), Some(10)));
        assert_eq!(regions[1].looped, Loop::Off);
        assert_eq!(regions[2].looped, Loop::AsNoted);
        let zone = &regions[3].zone;
        assert_eq!((zone.turns, zone.random), ([3, 1], [0.2, 0.6]));
        assert_eq!(zone.gains, [1.0, 0.0]);
    }

    #[test]
    fn keys_have_names_and_numbers() {
        for (text, number) in [("60", 60), ("c4", 60), ("C#4", 61), ("db4", 61), ("a-1", 9)] {
            assert_eq!(key(text), Some(number), "{text}");
        }
        for text in ["", "h4", "c", "c#", "é4", "c99999999999", "c2147483647"] {
            assert_eq!(key(text), None, "{text}");
        }
    }

    #[test]
    fn comments_end_where_they_should() {
        for (text, kept) in [
            ("a // b /* c\nd */ e", "a \nd */ e"),
            ("a //* b\nc", "a \nc"),
            ("a/b /* c // d\n e */f//", "a/b f"),
            ("a /* b", "a "),
            ("/", "/"),
            ("a/* *//b", "a/b"),
        ] {
            assert_eq!(without_comments(text), kept, "{text}");
        }
    }

    #[test]
    fn defined_names_can_stand_for_each_other() {
        let sample = |text: &str| read(text)[0].sample.clone();
        let order = "#define $B1 $A1\n#define $A1 piano\n<region> sample=$B1.wav";
        assert_eq!(sample(order), "piano.wav");
        let longest = "#define $A 1\n#define $AB 2\n<region> sample=$ABC$AC$D$.wav";
        assert_eq!(sample(longest), "2C1C$D$.wav");
        // Later ones count from there on.
        let again = "#define $A 1\n#define $A 2\n<region> sample=$A.wav";
        assert_eq!(sample(again), "2.wav");
        // One that stands for itself ends somewhere.
        assert!(sample("#define $A $A$A\n<region> sample=$A.wav").len() < 1000);
    }

    #[test]
    fn a_large_library_keeps_all_its_recordings() {
        let defines: String = (0..500)
            .map(|i| format!("#define $NAME{i} v{i}\n"))
            .collect();
        let lines = "sample=a_long_name_of_a_recording_$NAME7.wav key=$NAME8\n".repeat(100_000);
        let text = format!("{defines}<group>\n{lines}<region> sample=$NAME499.wav");
        assert_eq!(read(&text)[0].sample, "v499.wav");
    }

    /// Each of these took minutes or hours.
    #[test]
    fn hostile_texts_do_not_take_forever() {
        let end = "\n<region> sample=a.wav\n";
        let many: String = (0..200_000).map(|i| format!("#define $a{i} 1\n")).collect();
        let some: String = (0..9_000).map(|i| format!("#define $a{i} 1\n")).collect();
        let start = std::time::Instant::now();
        for (text, found) in [
            (format!("//{}{end}", "/*".repeat(2_000_000)), 1),
            (format!("{}{end}", "/*a*/b".repeat(1_000_000)), 1),
            (format!("{many}{end}"), 1),
            (format!("{end}{some}{}", "$b\n".repeat(2_000_000)), 1),
            (
                format!(
                    "<control> default_path={}\n{}",
                    "x".repeat(5_000_000),
                    end.repeat(8_000)
                ),
                8_000,
            ),
        ] {
            assert_eq!(read(&text).len(), found);
        }
        assert!(start.elapsed().as_secs() < 30);
    }

    #[test]
    fn nonsense_does_no_harm() {
        let good = "<control>note_offset=1\n<group>key=c4 volume=nan\n<region>sample=a b.wav\
                    \npan=9e9 lokey=-2147483648 hikey=2147483647 tune=inf //é\n/*";
        for end in (0..good.len()).filter(|i| good.is_char_boundary(*i)) {
            read(&good[..end]);
            read(&good[end..]);
        }
        read("<region>=<=<region sample==é= é=é <region>sample=a key=2147483647");
        read(&format!(
            "#define $a $a$a$a$a\n{}",
            "<region>sample=$a\n".repeat(50)
        ));
    }
}
