//! All commands, for the command line and for AI assistants alike.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

use anyhow::{bail, ensure, Context, Result};
use serde_json::{json, Map, Value};
use soundify_model::{Curve, Format, OscParam, Oscillator, OwnTable, ParamId, ParamSpec};
use soundify_remote::Note;

use crate::session::{Session, Sound};
use crate::{analysis, modulation, patterns, phrase, picture, render, wavetable};

/// Longest rendering in seconds.
const LONGEST_RENDER: f64 = 60.0;
/// Rendered after the last note, for its release.
const TAIL_SECONDS: f32 = 0.5;
/// How long the app may take to open.
const START_PATIENCE: Duration = Duration::from_secs(20);

const NOTES: &str = "List of notes: {\"key\": \"C4\" or 60, \"start\": seconds (0), \"length\": \
    seconds (1), \"velocity\": 0 to 1 (0.8)}, or only keys for a chord: [\"C3\", \"E3\", \"G3\"]. \
    Default: one C4";
const VALUES: &str = "Key to value, as list_parameters shows them: {\"osc_a_level\": \"-6 dB\", \
    \"osc_a_unison\": 7, \"osc_b_enabled\": true}. Times need their unit (\"200 ms\"), other plain numbers have the unit shown there";

/// What a command gives back.
pub struct Done {
    /// The answer.
    pub data: Value,
    /// A PNG file for those who can look at it.
    pub picture: Option<Vec<u8>>,
}

impl From<Value> for Done {
    fn from(data: Value) -> Self {
        Self {
            data,
            picture: None,
        }
    }
}

/// An argument of a command.
pub struct Argument {
    name: &'static str,
    /// As in a JSON schema; `any` leaves it open.
    kind: &'static str,
    required: bool,
    description: &'static str,
}

const fn needed(name: &'static str, kind: &'static str, description: &'static str) -> Argument {
    Argument {
        name,
        kind,
        required: true,
        description,
    }
}

const fn optional(name: &'static str, kind: &'static str, description: &'static str) -> Argument {
    Argument {
        name,
        kind,
        required: false,
        description,
    }
}

/// A command.
pub struct Command {
    /// Name of the command and of the tool.
    pub name: &'static str,
    /// What it does. The first sentence stands in the overview.
    pub description: &'static str,
    /// It changes neither the sound nor files.
    pub read_only: bool,
    arguments: &'static [Argument],
    action: fn(&mut Session, &Value) -> Result<Done>,
}

const OSCILLATOR: Argument = needed("oscillator", "string", "A, B or C");
const OVERWRITE: Argument = optional("overwrite", "boolean", "Replace an existing file");

/// All commands.
pub const COMMANDS: &[Command] = &[
    Command {
        name: "get_state",
        description: "Shows whether the app is open, and how many notes sound.",
        read_only: true,
        arguments: &[],
        action: get_state,
    },
    Command {
        name: "open_app",
        description: "Opens the Soundify window. A sound made in this session before moves into it.",
        read_only: false,
        arguments: &[optional("move_sound", "boolean", "If the app is already open: replace its sound by the one of this session")],
        action: open_app,
    },
    Command {
        name: "list_parameters",
        description: "Lists all parameters with range, default and possible values, and whether \
            set_modulation can move them.",
        read_only: true,
        arguments: &[optional("search", "string", "Only parameters with this text in key, name or group")],
        action: list_parameters,
    },
    Command {
        name: "get_sound",
        description: "Shows the current sound: every parameter that is not at its default, and the \
            modulation and the patterns of the sequencer. They can be given to set_sound, set_modulation and \
            set_patterns later.",
        read_only: true,
        arguments: &[optional("all", "boolean", "Also show parameters at their default")],
        action: get_sound,
    },
    Command {
        name: "set_parameters",
        description: "Changes parameters and leaves the others as they are. If one value is wrong, \
            nothing changes. Returns the values before and now. \
            Wavetables, warps and filter types that came later are in parameters with more_ in \
            their key: they count instead of the older parameter, unless they are at \"See ...\".",
        read_only: false,
        arguments: &[needed("parameters", "object", VALUES)],
        action: set_parameters,
    },
    Command {
        name: "set_sound",
        description: "Sets a whole sound: the given parameters, and all others to their default. \
            Own wavetables stay loaded and play where osc_a_own_table, osc_b_own_table or osc_c_own_table is On. The \
            modulation and the patterns stay too.",
        read_only: false,
        arguments: &[needed("parameters", "object", VALUES)],
        action: set_sound,
    },
    Command {
        name: "set_modulation",
        description: "Sets what moves the knobs: envelopes, LFOs, velocity and more. What is not \
            given stays as it is. Returns the modulation before and now. Speed, mode and times of \
            the sources are parameters (search list_parameters for lfo, env or macro).",
        read_only: false,
        arguments: &[
            optional("assignments", "array", modulation::ASSIGNMENTS),
            optional("lfo_shapes", "object", modulation::SHAPES),
            optional("tempo", "number", "Quarter notes per minute for synced LFOs, 20 to 400"),
        ],
        action: set_modulation,
    },
    Command {
        name: "set_patterns",
        description: "Writes patterns for the sequencer: melodies, basslines, chords. Patterns that are \
            not given stay as they are. Returns all patterns before and now. To hear one, set the \
            parameters seq_enabled and seq_pattern; then, with seq_start at Key, a key plays it, C4 as \
            written and other keys higher or lower.",
        read_only: false,
        arguments: &[needed("patterns", "object", patterns::PATTERNS)],
        action: set_patterns,
    },
    Command {
        name: "make_wavetable",
        description: "Gives an oscillator an own wavetable from harmonics, drawn cycles or a formula. It \
            replaces the oscillator's own wavetable. The knob osc_a_position (or b, c) moves through the frames.",
        read_only: false,
        arguments: &[
            OSCILLATOR,
            optional("frames", "array", "Needed without a formula: 1 to 64 frames, each {\"harmonics\": [levels, the fundamental first]} \
                or {\"samples\": [one cycle from -1 to 1]}"),
            optional("morph_to", "integer", "Fill up to this many frames (at most 64) that change evenly from one to the next; with a formula the number of frames (32)"),
            optional("morph", "string", "How frames change into each other: crossfade (default) or spectral (every harmonic moves in level and phase)"),
            optional("formula", "string", "Draws every frame, for example sin(w + 6 * y * sin(2 * w)). x: place in the cycle 0 to 1, \
                w: 2 pi x, y: 0 (first frame) to 1 (last), noise: chance -1 to 1; + - * / % ^ < > pi e; sin cos tan asin atan tanh abs \
                sign sqrt exp log floor round fract min(a, b) max(a, b) pow(a, b)"),
            optional("name", "string", "Shown in the app"),
        ],
        action: make_wavetable,
    },
    Command {
        name: "load_wavetable",
        description: "Loads a sound file (WAV, AIFF, FLAC, MP3, OGG) as own wavetable of an oscillator. It replaces the one there.",
        read_only: false,
        arguments: &[
            OSCILLATOR,
            needed("path", "string", "sound file with one or more cycles"),
            optional("cycle_length", "integer", "Samples per cycle; default: as noted in the file, or guessed"),
        ],
        action: load_wavetable,
    },
    Command {
        name: "save_wavetable",
        description: "Saves the own wavetable of an oscillator as a WAV file.",
        read_only: false,
        arguments: &[OSCILLATOR, needed("path", "string", "The .wav file"), OVERWRITE],
        action: save_wavetable,
    },
    Command {
        name: "play",
        description: "Plays notes in the open app and returns at once. The person hears them.",
        read_only: false,
        arguments: &[optional("notes", "array", NOTES)],
        action: play,
    },
    Command {
        name: "stop",
        description: "Stops what play has started.",
        read_only: false,
        arguments: &[],
        action: |session, _| Ok(session.in_app(json!({"cmd": "stop"}))?.into()),
    },
    Command {
        name: "render",
        description: "Calculates how the current sound plays the notes, without loudspeakers. \
            Returns loudness, brightness, width, the strongest partials at the loudest moment and a \
            picture, and writes files if asked to.",
        read_only: false,
        arguments: &[
            optional("notes", "array", NOTES),
            optional("parameters", "object", "Try these values without changing the sound; as in set_parameters"),
            optional("seconds", "number", "Length, at most 60; default: half a second after the last note"),
            optional("path", "string", "Write the sound to this .wav file"),
            optional("picture", "string", "Write the picture to this .png file"),
            OVERWRITE,
        ],
        action: render_sound,
    },
];

impl Command {
    /// Checks the arguments and runs the command.
    pub fn run(&self, session: &mut Session, arguments: &Value) -> Result<Done> {
        let given = arguments
            .as_object()
            .context("the arguments must be an object")?;
        for (name, value) in given {
            let argument = self.arguments.iter().find(|a| a.name == name);
            let argument =
                argument.with_context(|| format!("{} has no argument '{name}'", self.name))?;
            let fits = match argument.kind {
                "string" => value.is_string(),
                "boolean" => value.is_boolean(),
                "integer" => value.is_u64(),
                "number" => value.is_number(),
                "array" => value.is_array(),
                _ => value.is_object(),
            };
            ensure!(
                fits || value.is_null() && !argument.required,
                "'{name}' must be of the type {}",
                argument.kind
            );
        }
        for argument in self.arguments.iter().filter(|a| a.required) {
            ensure!(
                given.contains_key(argument.name),
                "{} needs '{}': {}",
                self.name,
                argument.name,
                argument.description
            );
        }
        (self.action)(session, arguments)
    }

    /// Must a value on the command line stay text, even if it looks like a number?
    pub fn takes_text(&self, name: &str) -> bool {
        self.arguments
            .iter()
            .any(|a| a.name == name && a.kind == "string")
    }

    /// The arguments as JSON schema.
    pub fn schema(&self) -> Value {
        let properties: Map<String, Value> = self
            .arguments
            .iter()
            .map(|a| {
                let schema = json!({"type": a.kind, "description": a.description});
                (a.name.to_owned(), schema)
            })
            .collect();
        let required: Vec<_> = self
            .arguments
            .iter()
            .filter(|a| a.required)
            .map(|a| a.name)
            .collect();
        json!({"type": "object", "properties": properties, "required": required})
    }

    /// Text for `help <command>`.
    pub fn help(&self) -> String {
        let mut text = format!("{}\n\n", self.description);
        for a in self.arguments {
            let needed = if a.required { ", needed" } else { "" };
            text += &format!(
                "  --{} ({}{needed})\n      {}\n",
                a.name, a.kind, a.description
            );
        }
        text
    }
}

// --- State and parameters ---

fn get_state(session: &mut Session, _: &Value) -> Result<Done> {
    Ok(match session.app_state()? {
        Some(state) => json!({"app_open": true, "sounding_notes": state["voices"]}),
        None => json!({"app_open": false}),
    }
    .into())
}

fn open_app(session: &mut Session, arguments: &Value) -> Result<Done> {
    if session.app_is_open() {
        // The person may be using the app's sound, so it is not replaced unasked.
        let mut answer = json!({"already_open": true});
        if session.has_unmoved_sound() {
            answer["hints"] = json!(["the app has its own sound; the one made in this session \
                before it was open is not in it. move_sound puts it there"]);
        }
        if arguments["move_sound"] == true {
            answer = json!({"already_open": true, "sound_of_this_session_moved_into_it": session.move_into_app()?});
        }
        return Ok(answer.into());
    }
    let name = if cfg!(windows) {
        "soundify.exe"
    } else {
        "soundify"
    };
    let program = std::env::current_exe()?.with_file_name(name);
    // Started directly, a Windows program would keep our output open, and whoever reads it
    // would wait until the window closes. The Explorer starts it apart from us.
    let mut command = if cfg!(windows) {
        let mut explorer = std::process::Command::new("explorer.exe");
        explorer.arg(&program);
        explorer
    } else {
        std::process::Command::new(&program)
    };
    ensure!(program.exists(), "{} is missing", program.display());
    // Its messages must not get between the answers on our standard output.
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    let mut app = command
        .spawn()
        .with_context(|| format!("cannot start {}", program.display()))?;
    let start = Instant::now();
    while !session.app_is_open() {
        // The Explorer ends at once in any case.
        if let Some(status) = app.try_wait()?.filter(|_| !cfg!(windows)) {
            bail!("Soundify closed again at once ({status}); it needs a screen");
        }
        ensure!(start.elapsed() < START_PATIENCE, "Soundify does not answer");
        std::thread::sleep(Duration::from_millis(100));
    }
    let moved = session.move_into_app()?;
    Ok(json!({"opened": true, "sound_of_this_session_moved_into_it": moved}).into())
}

fn list_parameters(_: &mut Session, arguments: &Value) -> Result<Done> {
    let search = arguments["search"]
        .as_str()
        .unwrap_or_default()
        .to_lowercase();
    let list: Vec<Value> = ParamId::all()
        .map(|id| (id, id.spec()))
        .filter(|(_, s)| {
            [&s.key, &s.name, s.group]
                .iter()
                .any(|t| t.to_lowercase().contains(&search))
        })
        .map(|(id, spec)| {
            let mut entry = json!({
                "key": spec.key,
                "name": spec.name,
                "default": spec.text(spec.default),
            });
            match choices(spec) {
                Some(names) => entry["choices"] = json!(names),
                None => entry["range"] = json!([spec.text(0.0), spec.text(1.0)]),
            }
            if id.part().is_some() {
                entry["can_be_modulated"] = json!(true);
            }
            entry
        })
        .collect();
    Ok(json!({ "parameters": list }).into())
}

/// The names a parameter chooses from.
fn choices(spec: &ParamSpec) -> Option<Vec<&'static str>> {
    match (spec.format, spec.curve) {
        // Only those that exist: the range may keep places for later ones.
        (Format::Choice(names), Curve::Steps { .. }) => Some(names.to_vec()),
        (Format::Switch, _) => Some(vec!["Off", "On"]),
        _ => None,
    }
}

fn get_sound(session: &mut Session, arguments: &Value) -> Result<Done> {
    let sound = session.sound()?;
    let all = arguments["all"] == true;
    let parameters: Map<String, Value> = ParamId::all()
        .filter(|id| all || sound.position(*id) != id.spec().default)
        .map(|id| (id.spec().key.clone(), text(&sound, id)))
        .collect();
    let mut answer = json!({
        "in": if session.app_is_open() { "the open app" } else { "this session" },
        "parameters": parameters,
        "modulation": modulation::describe(&sound)?,
        // Those of a newer version must not hide the rest of the sound.
        "patterns": patterns::describe(&sound).unwrap_or_else(|e| json!(format!("{e:#}"))),
    });
    for (which, name) in ["own_wavetable_a", "own_wavetable_b", "own_wavetable_c"]
        .iter()
        .enumerate()
    {
        if let Some(table) = sound.table(which)? {
            answer[name] = json!({"name": table.name(), "frames": table.frames().len()});
        }
    }
    Ok(answer.into())
}

fn text(sound: &Sound, id: ParamId) -> Value {
    id.spec().text(sound.position(id)).into()
}

/// Reads values by key as knob positions. All of them, or an error that names the wrong one.
fn read_values(parameters: &Value) -> Result<Vec<(ParamId, f32)>> {
    let values = parameters.as_object().into_iter().flatten();
    values
        .map(|(key, value)| {
            let id = ParamId::all()
                .find(|id| id.spec().key == *key)
                .with_context(|| format!("there is no parameter '{key}' (see list_parameters)"))?;
            Ok((id, read_value(id.spec(), value)?))
        })
        .collect()
}

fn read_value(spec: &ParamSpec, value: &Value) -> Result<f32> {
    let text = match value {
        Value::String(text) => text.clone(),
        Value::Bool(on) => if *on { "on" } else { "off" }.into(),
        Value::Number(number) => number.to_string(),
        _ => bail!("'{}' needs a text, a number, true or false", spec.key),
    };
    let real = spec.format.parse(&text);
    let real = real.filter(|v| v.is_finite() && has_right_unit(spec.format, &text));
    let (min, max) = (spec.curve.value(0.0), spec.curve.value(1.0));
    // Texts are rounded, so the largest value may read as a little more.
    let slack = (max - min).abs() * 0.001;
    let fits = real.filter(|v| (min - slack..=max + slack).contains(v));
    fits.map(|v| spec.curve.position(v)).with_context(|| {
        let wanted = match choices(spec) {
            Some(names) => format!("one of: {}", names.join(", ")),
            None => format!("{} to {}", spec.text(0.0), spec.text(1.0)),
        };
        format!("'{}' cannot be {value}; it takes {wanted}", spec.key)
    })
}

/// Reading is generous for people at the knobs, who see at once what happened. Here "5 min"
/// must not become 5 seconds, and a time needs its unit.
fn has_right_unit(format: Format, text: &str) -> bool {
    let unit = text
        .trim()
        .trim_start_matches(|c: char| "0123456789.+-".contains(c));
    let unit = unit.trim().to_lowercase();
    let allowed: &[&str] = match format {
        Format::Percent => &["", "%"],
        Format::Pan => &["", "l", "r", "c"],
        Format::Decibels => &["", "db", "inf", "inf db"],
        Format::Cents => &["", "ct"],
        Format::Semitones | Format::Pitch => &["", "st"],
        Format::Octaves => &["", "oct"],
        Format::Seconds => &["ms", "s"],
        Format::Hertz => &["", "hz", "khz"],
        Format::Ratio => &["", ": 1", ":1"],
        Format::Count => &[""],
        Format::Switch | Format::Key | Format::Choice(_) => return true,
    };
    allowed.contains(&unit.as_str())
}

fn set_parameters(session: &mut Session, arguments: &Value) -> Result<Done> {
    let values = read_values(&arguments["parameters"])?;
    ensure!(!values.is_empty(), "no parameters given");
    apply(session, &values)
}

fn set_sound(session: &mut Session, arguments: &Value) -> Result<Done> {
    let given = read_values(&arguments["parameters"])?;
    let mut values: Vec<_> = ParamId::all().map(|id| (id, id.spec().default)).collect();
    for (id, position) in given {
        values[id.index()].1 = position;
    }
    apply(session, &values)
}

/// Sets knob positions and reports what has changed.
fn apply(session: &Session, values: &[(ParamId, f32)]) -> Result<Done> {
    let before = session.sound()?;
    let positions: Map<String, Value> = values
        .iter()
        .map(|(id, position)| (id.spec().key.clone(), json!(position)))
        .collect();
    let place = session.change(json!({"cmd": "set", "params": positions}))?;
    let now = session.sound()?;
    let changed: Map<String, Value> = values
        .iter()
        .filter(|(id, _)| before.position(*id) != now.position(*id))
        .map(|(id, _)| {
            let change = json!({"before": text(&before, *id), "now": text(&now, *id)});
            (id.spec().key.clone(), change)
        })
        .collect();
    let mut answer = json!({"in": place, "changed": changed});
    let hints = hints(&now, values);
    if !hints.is_empty() {
        answer["hints"] = json!(hints);
    }
    Ok(answer.into())
}

/// Changes that cannot be heard because their oscillator is off.
fn hints(sound: &Sound, values: &[(ParamId, f32)]) -> Vec<String> {
    Oscillator::ALL
        .map(|o| (o, format!("osc_{}_", o.letter().to_lowercase())))
        .iter()
        .filter(|(oscillator, prefix)| {
            let off = sound.position(ParamId::osc(*oscillator, OscParam::Enabled)) < 0.5;
            let touched = values.iter().any(|(id, position)| {
                id.spec().key.starts_with(prefix.as_str()) && *position != id.spec().default
            });
            off && touched
        })
        .map(|(_, prefix)| format!("{prefix}enabled is Off, so its settings are silent"))
        .collect()
}

fn set_modulation(session: &mut Session, arguments: &Value) -> Result<Done> {
    let before = session.sound()?;
    let mut command = modulation::read(&before, arguments)?;
    command["cmd"] = json!("set_modulation");
    let place = session.change(command)?;
    let now = modulation::describe(&session.sound()?)?;
    Ok(json!({"in": place, "before": modulation::describe(&before)?, "now": now}).into())
}

fn set_patterns(session: &mut Session, arguments: &Value) -> Result<Done> {
    let before = session.sound()?;
    let clips = patterns::read(&before, &arguments["patterns"])?;
    let place = session.change(json!({"cmd": "set_clips", "clips": clips}))?;
    let now = session.sound()?;
    let mut was = patterns::describe(&before)?;
    // So that giving it back empties the ones that are new.
    for number in arguments["patterns"]
        .as_object()
        .into_iter()
        .flat_map(Map::keys)
    {
        if was[number].is_null() {
            was[number] = Value::Null;
        }
    }
    let mut answer = json!({"in": place, "before": was, "now": patterns::describe(&now)?});
    if now.position(ParamId::sequencer().enabled) < 0.5 {
        answer["hints"] = json!(["seq_enabled is Off, so no pattern plays"]);
    }
    Ok(answer.into())
}

// --- Wavetables ---

fn oscillator(arguments: &Value) -> Result<usize> {
    match arguments["oscillator"].as_str() {
        Some("A" | "a") => Ok(0),
        Some("B" | "b") => Ok(1),
        Some("C" | "c") => Ok(2),
        _ => bail!("oscillator must be A, B or C"),
    }
}

fn use_table(session: &Session, which: usize, table: &OwnTable) -> Result<Done> {
    let replaced = session
        .sound()?
        .table(which)?
        .map(|old| wavetable::keep(&old));
    let replaced = replaced.transpose()?;
    let command = json!({"cmd": "set_table", "oscillator": which, "table": table.to_text()});
    let place = session.change(command)?;
    let enabled = ParamId::osc(Oscillator::ALL[which], OscParam::Enabled);
    let mut answer = json!({"in": place, "name": table.name(), "frames": table.frames().len()});
    if let Some(file) = replaced {
        answer["replaced_wavetable_kept_in"] = json!(file);
    }
    if session.sound()?.position(enabled) < 0.5 {
        answer["hints"] = json!(["the oscillator is Off, so it is silent"]);
    }
    Ok(answer.into())
}

fn make_wavetable(session: &mut Session, arguments: &Value) -> Result<Done> {
    let table = wavetable::from_arguments(arguments)?;
    use_table(session, oscillator(arguments)?, &table)
}

fn load_wavetable(session: &mut Session, arguments: &Value) -> Result<Done> {
    let which = oscillator(arguments)?;
    let sound = soundify_files::read(path(arguments, "path").as_ref())?;
    let length = match arguments["cycle_length"].as_u64() {
        None => sound.cycle_len,
        Some(n) => usize::try_from(n)
            .ok()
            .filter(|n| (2..=soundify_files::LONGEST_CYCLE).contains(n))
            .with_context(|| {
                format!(
                    "cycle_length must be 2 to {}",
                    soundify_files::LONGEST_CYCLE
                )
            })?,
    };
    let table = OwnTable::from_recording(&sound.name, &sound.samples, length);
    use_table(session, which, &table)
}

fn save_wavetable(session: &mut Session, arguments: &Value) -> Result<Done> {
    let table = session.sound()?.table(oscillator(arguments)?)?;
    let table = table.context("this oscillator has no own wavetable")?;
    let path = new_file(arguments, "path", "wav")?.context("path is empty")?;
    wavetable::write(&table, &path)?;
    Ok(json!({"written": path}).into())
}

// --- Sound ---

fn play(session: &mut Session, arguments: &Value) -> Result<Done> {
    let notes = phrase::read(&arguments["notes"])?;
    let list: Vec<Value> = notes.iter().map(Note::to_json).collect();
    session.in_app(json!({"cmd": "play", "notes": list}))?;
    Ok(json!({"playing_for_seconds": end(&notes)}).into())
}

fn end(notes: &[Note]) -> f32 {
    notes.iter().fold(0.0, |e, n| e.max(n.start + n.length))
}

fn render_sound(session: &mut Session, arguments: &Value) -> Result<Done> {
    let notes = phrase::read(&arguments["notes"])?;
    let mut sound = session.sound()?;
    for (id, position) in read_values(&arguments["parameters"])? {
        sound.positions[id.index()] = position;
    }
    let seconds = match arguments["seconds"].as_f64() {
        Some(n) => {
            ensure!(
                n > 0.0 && n <= LONGEST_RENDER,
                "seconds must be above 0 and at most {LONGEST_RENDER}"
            );
            n as f32
        }
        None => (end(&notes) + TAIL_SECONDS).min(LONGEST_RENDER as f32),
    };
    // Before the work, so that a wrong path is noticed at once.
    let wav = new_file(arguments, "path", "wav")?;
    let png = new_file(arguments, "picture", "png")?;
    let stereo = render::render(&sound, &notes, seconds)?;
    let mut answer = analysis::describe(&stereo);
    answer["seconds"] = json!(stereo.left.len() as f32 / render::RATE as f32);
    answer["picture_shows"] = json!(picture::LEGEND);
    let drawn = picture::draw(&stereo)?;
    if let Some(path) = wav {
        let samples = stereo.left.iter().zip(&stereo.right);
        let samples = samples.flat_map(|(l, r)| [*l, *r]);
        soundify_files::write(&path, render::RATE, 2, samples)?;
        answer["written"] = json!(path);
    }
    if let Some(path) = png {
        std::fs::write(&path, &drawn).with_context(|| path.display().to_string())?;
        answer["picture_written"] = json!(path);
    }
    Ok(Done {
        data: answer,
        picture: Some(drawn),
    })
}

fn path(arguments: &Value, name: &str) -> PathBuf {
    PathBuf::from(arguments[name].as_str().unwrap_or_default())
}

/// The file that the argument names, if it may be written. `None` without the argument.
fn new_file(arguments: &Value, name: &str, ending: &str) -> Result<Option<PathBuf>> {
    if arguments[name].is_null() {
        return Ok(None);
    }
    let path = std::path::absolute(path(arguments, name)).context("the path is empty")?;
    let has_ending = |p: &Path| {
        p.extension()
            .is_some_and(|e| e.eq_ignore_ascii_case(ending))
    };
    ensure!(has_ending(&path), "the file name must end with .{ending}");
    ensure!(
        arguments["overwrite"] == true || !path.exists(),
        "{} exists already; overwrite replaces it",
        path.display()
    );
    Ok(Some(path))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session() -> Session {
        Session::new("/no/such/file".into(), true)
    }

    fn run(session: &mut Session, name: &str, arguments: Value) -> Result<Value> {
        let command = COMMANDS.iter().find(|c| c.name == name).unwrap();
        command.run(session, &arguments).map(|d| d.data)
    }

    #[test]
    fn every_value_that_is_shown_can_be_set() {
        for spec in ParamId::all().map(ParamId::spec) {
            let mut texts = vec![spec.text(0.0), spec.text(1.0), spec.text(spec.default)];
            if let Some(names) = choices(spec) {
                texts = names.iter().map(|n| n.to_string()).collect();
            }
            for text in texts {
                let position = read_value(spec, &json!(text)).unwrap();
                assert_eq!(spec.text(position), text, "{}", spec.key);
            }
        }
    }

    #[test]
    fn a_sound_can_be_kept_and_brought_back() {
        let s = &mut session();
        let sound = json!({"osc_b_enabled": true, "osc_a_unison": 7, "osc_a_level": "-6 dB"});
        run(s, "set_parameters", json!({ "parameters": sound })).unwrap();
        let kept = run(s, "get_sound", json!({})).unwrap()["parameters"].clone();
        run(s, "set_sound", json!({"parameters": {}})).unwrap();
        assert_eq!(
            run(s, "get_sound", json!({})).unwrap()["parameters"],
            json!({})
        );
        run(s, "set_sound", json!({ "parameters": kept })).unwrap();
        assert_eq!(run(s, "get_sound", json!({})).unwrap()["parameters"], kept);
        assert_eq!(kept.as_object().unwrap().len(), 3, "{kept}");
    }

    #[test]
    fn one_wrong_value_changes_nothing() {
        let s = &mut session();
        for (key, value, hint) in [
            ("osc_b_unison", json!(17), "1 to 16"),
            ("osc_b_table", json!("Trumpet"), "Vocal"),
            ("osc_b_enabled", json!("maybe"), "Off, On"),
            ("osc_b_unisom", json!(2), "list_parameters"),
            ("osc_b_level", json!([]), "a text"),
            ("amp_attack", json!(5), "ms"),
            ("amp_attack", json!("5 min"), "ms"),
            ("osc_b_level", json!("50 %"), "dB"),
        ] {
            let parameters = json!({"osc_a_unison": 5, key: value});
            let problem = run(s, "set_parameters", json!({ "parameters": parameters }));
            let problem = format!("{:#}", problem.unwrap_err());
            assert!(problem.contains(hint), "{problem}");
        }
        assert_eq!(
            run(s, "get_sound", json!({})).unwrap()["parameters"],
            json!({})
        );
    }

    #[test]
    fn render_measures_the_note_and_can_try_values() {
        let s = &mut session();
        // A single sine: the own wavetable must be there from the first sample on.
        let sine = json!({"oscillator": "A", "frames": [{"harmonics": [1]}]});
        run(s, "make_wavetable", sine).unwrap();
        let only_a = json!({"osc_a_unison": 1});
        run(s, "set_parameters", json!({ "parameters": only_a })).unwrap();
        let heard = run(s, "render", json!({"notes": ["A4"]})).unwrap();
        let partials = heard["strongest_partials"].as_array().unwrap();
        assert!(
            (partials[0]["hz"].as_f64().unwrap() - 440.0).abs() < 1.0,
            "{heard}"
        );
        assert_eq!(partials.len(), 1, "{heard}");
        let louder = json!({"notes": ["A4"], "parameters": {"osc_a_level": "-inf dB"}});
        assert_eq!(run(s, "render", louder).unwrap()["silent"], true);
        assert_eq!(run(s, "render", json!({"notes": ["A4"]})).unwrap(), heard);
    }

    #[test]
    fn modulation_is_set_shown_and_rendered() {
        let s = &mut session();
        let render = json!({"notes": ["A4"]});
        let plain = run(s, "render", render.clone()).unwrap();
        // Velocity pulls the level all the way down.
        let given = json!({
            "assignments": [{"source": "velocity", "target": "osc_a_level", "depth": -1}],
            "lfo_shapes": {"lfo_2": [[0, 1], [0.5, 0.25, 0.5], [1, 1]]},
            "tempo": 90,
        });
        run(s, "set_modulation", given).unwrap();
        let quiet = run(s, "render", render.clone()).unwrap();
        assert_ne!(quiet, plain);

        let kept = run(s, "get_sound", json!({})).unwrap()["modulation"].clone();
        assert_eq!(kept["lfo_shapes"]["lfo_2"][1], json!([0.5, 0.25, 0.5]));
        assert_eq!(kept["tempo"], 90.0);
        // Shapes at their default are shown too, or giving them back would not restore them.
        let ramp = json!({"lfo_shapes": {"lfo_1": [[0, 0], [1, 1]]}});
        let before = run(s, "set_modulation", ramp).unwrap()["before"].clone();
        let back = run(s, "set_modulation", before).unwrap();
        assert_ne!(back["before"], kept);
        assert_eq!(back["now"], kept);
        // An empty list removes the assignments and leaves the rest.
        run(s, "set_modulation", json!({"assignments": []})).unwrap();
        assert_eq!(run(s, "render", render.clone()).unwrap(), plain);
        let now = run(s, "get_sound", json!({})).unwrap()["modulation"].clone();
        assert_eq!(now["lfo_shapes"], kept["lfo_shapes"]);
        // What was shown can be given back.
        run(s, "set_modulation", kept.clone()).unwrap();
        assert_eq!(run(s, "get_sound", json!({})).unwrap()["modulation"], kept);
        assert_eq!(run(s, "render", render).unwrap(), quiet);

        for (wrong, hint) in [
            (json!({}), "give"),
            (
                json!({"assignments": [{"source": "lfo_11", "target": "master"}]}),
                "lfo_1",
            ),
            (
                json!({"assignments": [{"source": "lfo_1", "target": "osc_a_enabled"}]}),
                "modulated",
            ),
            (
                json!({"assignments": [{"source": "lfo_1", "target": "master", "depth": 25}]}),
                "-1 to 1",
            ),
            (json!({"lfo_shapes": {"lfo_1": [[0, 1]]}}), "2 to"),
            (json!({"tempo": 1000}), "400"),
        ] {
            let problem = run(s, "set_modulation", wrong).unwrap_err();
            assert!(format!("{problem:#}").contains(hint), "{problem:#}");
        }
        assert_eq!(run(s, "get_sound", json!({})).unwrap()["modulation"], kept);
    }

    #[test]
    fn patterns_are_set_shown_and_rendered() {
        let s = &mut session();
        let on = json!({"parameters": {"seq_enabled": true, "seq_pattern": 3}});
        run(s, "set_parameters", on).unwrap();
        let render = json!({"notes": ["C4"]});
        let silent = run(s, "render", render.clone()).unwrap();
        let bass = json!({"beats": 2, "notes": [
            {"key": "A2", "start": 0, "length": 0.5},
            {"key": 47, "start": 1.5, "length": 0.015625, "velocity": 0.5, "chance": 0.25},
        ]});
        let given = json!({"patterns": {"3": bass, "12": bass}});
        let first = run(s, "set_patterns", given).unwrap();
        assert_eq!(first["before"], json!({"3": null, "12": null}));
        let kept = first["now"].clone();
        assert_eq!(kept["3"]["notes"][0]["key"], 45);
        assert_eq!(kept["3"]["notes"][1]["chance"], 0.25);
        assert_eq!(run(s, "get_sound", json!({})).unwrap()["patterns"], kept);
        let heard = run(s, "render", render).unwrap();
        assert_ne!(heard, silent);

        let emptied = json!({"patterns": {"3": null}});
        let change = run(s, "set_patterns", emptied).unwrap();
        assert_eq!(change["before"], kept);
        assert!(change["now"]["3"].is_null() && change["now"]["12"] == kept["12"]);
        let back = run(s, "set_patterns", json!({"patterns": kept})).unwrap();
        assert_eq!(back["now"], kept);

        let note = |n: Value| json!({"1": {"beats": 1, "notes": [n]}});
        for (wrong, hint) in [
            (json!({}), "no patterns"),
            (json!({"0": null}), "1 to 12"),
            (json!({"1": {"beats": 65, "notes": []}}), "1 to 64"),
            (json!({"1": {"beats": 4}}), "list"),
            (note(json!({"key": "C3", "start": 0})), "note 1: length"),
            (note(json!({"key": "C3", "start": 1, "length": 1})), "end"),
            (note(json!({"key": "H3", "start": 0, "length": 1})), "key"),
            (note(json!({"pitch": 60})), "'pitch'"),
        ] {
            let wrong = json!({"patterns": wrong});
            let problem = run(s, "set_patterns", wrong).unwrap_err();
            assert!(format!("{problem:#}").contains(hint), "{problem:#}");
        }
        assert_eq!(run(s, "get_sound", json!({})).unwrap()["patterns"], kept);
    }

    #[test]
    fn patterns_of_a_newer_version_are_kept_and_hide_nothing_else() {
        let s = &mut session();
        // The connection refuses them, so only the app can have them.
        let mut sound = s.sound().unwrap();
        sound.clips = Some(r#"{"format":99}"#.into());
        assert!(patterns::describe(&sound).is_err());
        assert!(patterns::read(&sound, &json!({"1": null})).is_err());
        let notes = phrase::read(&Value::Null).unwrap();
        assert!(render::render(&sound, &notes, 0.1).is_ok());
        sound.positions[ParamId::sequencer().enabled.index()] = 1.0;
        assert!(render::render(&sound, &notes, 0.1).is_err());
    }

    #[test]
    fn files_are_only_replaced_when_asked() {
        let folder = std::env::temp_dir().join(format!("soundify-cli-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let (wav, s) = (folder.join("a.wav"), &mut session());
        let render = json!({"path": wav, "seconds": 0.1});
        run(s, "render", render.clone()).unwrap();
        assert!(run(s, "render", render).is_err());
        run(
            s,
            "render",
            json!({"path": wav, "seconds": 0.1, "overwrite": true}),
        )
        .unwrap();
        assert!(run(s, "render", json!({"path": folder.join("a.txt")})).is_err());

        // A saved wavetable is the same after loading.
        let frames = json!([{"harmonics": [1]}, {"harmonics": [1, 0.5, 0.3]}]);
        let made = json!({"oscillator": "B", "frames": frames, "morph_to": 8});
        run(s, "make_wavetable", made).unwrap();
        let table = folder.join("table.wav");
        run(
            s,
            "save_wavetable",
            json!({"oscillator": "B", "path": table}),
        )
        .unwrap();
        let loaded = run(
            s,
            "load_wavetable",
            json!({"oscillator": "A", "path": table}),
        )
        .unwrap();
        assert_eq!(loaded["frames"], 8);

        // Replacing a table keeps the old one.
        let other = json!({"oscillator": "A", "frames": [{"harmonics": [0, 1]}]});
        let other = run(s, "make_wavetable", other).unwrap();
        let kept = other["replaced_wavetable_kept_in"].as_str().unwrap();
        let back = run(
            s,
            "load_wavetable",
            json!({"oscillator": "A", "path": kept}),
        )
        .unwrap();
        assert_eq!(back["frames"], 8);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn arguments_are_checked() {
        let s = &mut session();
        for (name, arguments) in [
            ("render", json!({"second": 1})),
            ("render", json!({"seconds": "1"})),
            ("render", json!({"seconds": 1000})),
            ("save_wavetable", json!({"oscillator": "A"})),
            (
                "save_wavetable",
                json!({"oscillator": "A", "path": "x.wav"}),
            ),
            (
                "make_wavetable",
                json!({"oscillator": "D", "frames": [{"harmonics": [1]}]}),
            ),
        ] {
            assert!(
                run(s, name, arguments.clone()).is_err(),
                "{name} {arguments}"
            );
        }
    }
}
