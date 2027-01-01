//! Writes `THIRD-PARTY.txt`: every library inside the programs, with its licence.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

/// Lies in the repository, in every package, and inside the app.
const FILE: &str = "THIRD-PARTY.txt";
const PROGRAMS: [&str; 3] = ["soundify-app", "soundify-cli", "soundify-plugin"];
const TARGETS: [&str; 2] = ["x86_64-pc-windows-msvc", "x86_64-unknown-linux-gnu"];
/// Names of files with a licence begin like this.
const BEGINNINGS: [&str; 8] = [
    "licens",
    "licenc",
    "copying",
    "copyright",
    "notice",
    "unlicens",
    "ofl",
    "ufl",
];
/// For libraries without a file: whose copy of the same text is taken, by the file's name.
const USUAL: [(&str, &str); 3] = [
    ("Apache-2.0", "LICENSE-APACHE"),
    ("Unlicense", "UNLICENSE"),
    ("Zlib", "LICENSE-ZLIB"),
];
const MIT: &str = include_str!("mit.txt");
const BOOST: &str = include_str!("boost.txt");
const LINE: &str =
    "\n================================================================================\n";

/// A library from somewhere else.
struct Library {
    /// Name and version.
    name: String,
    licence: String,
    home: String,
    authors: String,
    folder: PathBuf,
    /// From a git repository, whose licence often lies further up.
    from_git: bool,
}

/// Writes the list, or with `only_check` tells whether it is up to date.
pub fn run(only_check: bool) -> Result<(), String> {
    let list = list()?;
    // Git may have changed the ends of the lines on Windows.
    let old = std::fs::read_to_string(FILE).map(|t| t.replace('\r', ""));
    let Some(difference) = first_difference(&old.unwrap_or_default(), &list) else {
        return Ok(());
    };
    if only_check {
        return Err(format!(
            "{FILE} is out of date: run `cargo xtask licences` and look at what changed.\n\
             {difference}"
        ));
    }
    std::fs::write(FILE, list).map_err(|e| format!("cannot write {FILE}: {e}"))
}

/// Where two texts part, or `None` if they are the same.
fn first_difference(old: &str, new: &str) -> Option<String> {
    if old == new {
        return None;
    }
    let mut lines = (1..).zip(old.split('\n').zip(new.split('\n')));
    Some(match lines.find(|(_, (old, new))| old != new) {
        Some((i, (old, new))) => format!("First in line {i}:\n- {old:?}\n+ {new:?}"),
        None => "One of them ends earlier.".to_owned(),
    })
}

fn list() -> Result<String, String> {
    let mut libraries = BTreeMap::new();
    for target in TARGETS {
        collect(&metadata(target)?, &mut libraries)
            .ok_or("cargo metadata looks different than expected")?;
    }
    let files: Vec<_> = libraries.values().map(files).collect();
    let mut texts: BTreeMap<String, BTreeSet<&str>> = BTreeMap::new();
    for (library, own) in libraries.values().zip(&files) {
        let chosen = match chosen(&library.licence, own) {
            found if !found.is_empty() => found,
            // Git may have changed the ends of the lines in our own copies on Windows.
            _ => vec![usual(library, &files)?.replace('\r', "")],
        };
        for text in chosen {
            texts.entry(text).or_default().insert(&library.name);
        }
    }
    let mut out = String::from(
        "Soundify is free software under the GNU General Public License, version 3.\n\
         It contains the libraries and fonts below, with their own licences. The list is\n\
         made by `cargo xtask licences`.\n\n\
         The programs are built with Rust and contain its standard library\n\
         (MIT OR Apache-2.0, https://github.com/rust-lang/rust).\n\
         The instruments come from the Versilian Community Sample Library, public domain\n\
         (CC0), https://github.com/sgossner/VCSL.\n\n",
    );
    for Library {
        name,
        licence,
        home,
        ..
    } in libraries.values()
    {
        let _ = writeln!(out, "{}", format!("{name}: {licence}  {home}").trim_end());
    }
    for (text, names) in texts {
        out.push_str(LINE);
        let names: Vec<_> = names.into_iter().collect();
        let _ = writeln!(out, "{}\n\n{text}", wrapped(&names));
    }
    Ok(out)
}

/// Names with commas between them, in lines that fit into a window.
fn wrapped(names: &[&str]) -> String {
    let mut out = String::from("Used by:");
    let mut width = out.len();
    for (i, name) in names.iter().enumerate() {
        if width + name.len() > 78 {
            out.push('\n');
            width = 0;
        } else {
            out.push(' ');
        }
        out.push_str(name);
        if i + 1 < names.len() {
            out.push(',');
        }
        width += name.len() + 2;
    }
    out
}

fn metadata(target: &str) -> Result<Value, String> {
    let output = Command::new("cargo")
        .args(["metadata", "--format-version", "1", "--locked"])
        .args(["--filter-platform", target])
        .output()
        .map_err(|e| format!("cannot start cargo: {e}"))?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).into_owned());
    }
    serde_json::from_slice(&output.stdout).map_err(|e| format!("cargo metadata: {e}"))
}

/// Everything that the programs need when they run, by name and version.
fn collect(metadata: &Value, libraries: &mut BTreeMap<String, Library>) -> Option<()> {
    let by_id = |list: &'_ Value| -> Option<BTreeMap<String, Value>> {
        let entry = |v: &Value| Some((v["id"].as_str()?.to_owned(), v.clone()));
        list.as_array()?.iter().map(entry).collect()
    };
    let packages = by_id(&metadata["packages"])?;
    let nodes = by_id(&metadata["resolve"]["nodes"])?;
    let is_program = |p: &Value| PROGRAMS.iter().any(|name| p["name"] == *name);
    let mut open: Vec<&str> = packages
        .iter()
        .filter(|(_, p)| is_program(p))
        .map(|(id, _)| id.as_str())
        .collect();
    let mut seen = BTreeSet::new();
    while let Some(id) = open.pop() {
        if !seen.insert(id) {
            continue;
        }
        for needed in nodes.get(id)?["deps"].as_array()? {
            // The others are for building and testing.
            let kinds = needed["dep_kinds"].as_array()?;
            if kinds.iter().any(|k| k["kind"].is_null()) {
                open.push(needed["pkg"].as_str()?);
            }
        }
        let package = packages.get(id)?;
        let Some(source) = package["source"].as_str() else {
            continue;
        };
        let text = |key: &str| package[key].as_str().unwrap_or_default().to_owned();
        let authors = package["authors"].as_array()?.iter();
        let name = format!("{} {}", text("name"), text("version"));
        let library = Library {
            licence: text("license"),
            home: text("repository"),
            authors: authors
                .filter_map(|a| Some(a.as_str()?.split(" <").next()?.to_owned()))
                .collect::<Vec<_>>()
                .join(", "),
            folder: Path::new(package["manifest_path"].as_str()?)
                .parent()?
                .to_owned(),
            from_git: source.starts_with("git+"),
            name: name.clone(),
        };
        libraries.insert(name, library);
    }
    Some(())
}

/// Name and text of every licence that comes with a library, in a fixed order.
fn files(library: &Library) -> Vec<(String, String)> {
    let mut found = BTreeMap::new();
    look_into(&library.folder, 2, "", &mut found);
    let mut folder = library.folder.as_path();
    while library.from_git && found.is_empty() && !folder.join(".git").exists() {
        let Some(above) = folder.parent() else {
            break;
        };
        folder = above;
        look_into(folder, 0, "", &mut found);
    }
    found.into_iter().collect()
}

fn look_into(folder: &Path, deeper: u8, before: &str, found: &mut BTreeMap<String, String>) {
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        let place = format!("{before}{name}");
        if path.is_dir() {
            if deeper > 0 {
                look_into(&path, deeper - 1, &format!("{place}/"), found);
            }
            continue;
        }
        let small = name.to_lowercase();
        let of_a_font = before.ends_with("fonts/") && small.ends_with(".txt");
        if !of_a_font && !BEGINNINGS.iter().any(|b| small.starts_with(b)) || small.ends_with(".rs")
        {
            continue;
        }
        if let Ok(text) = std::fs::read(&path) {
            let text = String::from_utf8_lossy(&text).replace('\r', "");
            let lines: Vec<_> = text.lines().map(str::trim_end).collect();
            let text = lines.join("\n").trim_matches('\n').to_owned();
            if !text.is_empty() {
                found.insert(place, text);
            }
        }
    }
}

/// The texts that count. Whoever may choose between MIT and Apache takes the short one.
fn chosen(licence: &str, files: &[(String, String)]) -> Vec<String> {
    let is = |name: &str, part: &str| name.to_uppercase().contains(part);
    let may_choose = !licence.contains("AND") && files.iter().any(|(name, _)| is(name, "MIT"));
    files
        .iter()
        .filter(|(name, _)| !(may_choose && is(name, "APACHE")))
        .map(|(_, text)| text.clone())
        .collect()
}

/// The text for a library that comes without one.
fn usual(library: &Library, files: &[Vec<(String, String)>]) -> Result<String, String> {
    let Library {
        name,
        licence,
        authors,
        ..
    } = library;
    if licence.contains("MIT") {
        let who = if authors.is_empty() {
            "the authors"
        } else {
            authors
        };
        return Ok(MIT.replace("AUTHORS", who).trim_end().to_owned());
    }
    if licence.contains("BSL-1.0") {
        return Ok(BOOST.trim_end().to_owned());
    }
    if licence == "CC0-1.0" {
        // It asks for nothing.
        let text = "Public domain: https://creativecommons.org/publicdomain/zero/1.0/";
        return Ok(text.to_owned());
    }
    let same = USUAL.iter().find_map(|(id, file)| {
        let mut all = files.iter().flatten();
        let text = all.find(|(name, _)| licence.contains(id) && name == file)?;
        Some(text.1.clone())
    });
    same.ok_or_else(|| format!("{name} ({licence}) has no licence text: add it by hand"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_difference_is_shown_with_its_line() {
        assert_eq!(first_difference("a\nb", "a\nb"), None);
        let found = first_difference("a\nb", "a\nc").unwrap();
        assert_eq!(found, "First in line 2:\n- \"b\"\n+ \"c\"");
        assert!(first_difference("a", "a\nb").is_some());
    }

    #[test]
    fn the_short_licence_is_taken_only_if_there_is_a_choice() {
        let files = [
            ("LICENSE-APACHE", "a"),
            ("LICENSE-MIT", "m"),
            ("NOTICE", "n"),
        ];
        let files = files.map(|(name, text)| (name.to_owned(), text.to_owned()));
        assert_eq!(chosen("MIT OR Apache-2.0", &files), ["m", "n"]);
        assert_eq!(chosen("MIT AND Apache-2.0", &files), ["a", "m", "n"]);
        assert_eq!(chosen("Apache-2.0", &files[..1]), ["a"]);
    }
}
