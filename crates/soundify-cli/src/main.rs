//! Soundify on the command line, and as MCP server for AI assistants such as Claude Code.
//! Both offer the same commands (`commands.rs`).

mod analysis;
mod commands;
mod mcp;
mod modulation;
mod patterns;
mod phrase;
mod picture;
mod render;
mod session;
mod wavetable;

use std::process::ExitCode;

use anyhow::{bail, Context, Result};
use serde_json::{json, Map, Value};

use commands::{Command, COMMANDS};
use session::Session;

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let words: Vec<&str> = arguments.iter().map(String::as_str).collect();
    let result = match words[..] {
        [] | ["help" | "--help" | "-h"] => {
            print!("{}", overview());
            Ok(())
        }
        ["help", name] => find(name).map(|c| print!("{}", c.help())),
        ["mcp"] => mcp::serve(&mut Session::lasting()),
        [name, ref rest @ ..] => run(name, rest),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(problem) => {
            eprintln!("{problem:#}");
            ExitCode::FAILURE
        }
    }
}

fn run(name: &str, rest: &[&str]) -> Result<()> {
    let command = find(name)?;
    let arguments = read_arguments(command, rest)?;
    let answer = command.run(&mut Session::single(), &arguments)?;
    println!("{:#}", answer.data);
    Ok(())
}

fn find(name: &str) -> Result<&'static Command> {
    let name = name.replace('-', "_");
    COMMANDS
        .iter()
        .find(|c| c.name == name)
        .with_context(|| format!("there is no command '{name}'; `soundify-cli help` lists them"))
}

/// `--name value` pairs. A value that is JSON is read as such, everything else is text;
/// `--json '{…}'` gives several arguments at once.
fn read_arguments(command: &Command, words: &[&str]) -> Result<Value> {
    let mut arguments = Map::new();
    let mut words = words.iter();
    while let Some(word) = words.next() {
        let name = word
            .strip_prefix("--")
            .with_context(|| format!("expected --name instead of '{word}'"))?;
        let value = *words
            .next()
            .with_context(|| format!("--{name} needs a value"))?;
        if name == "json" {
            match serde_json::from_str(value).context("--json")? {
                Value::Object(more) => arguments.extend(more),
                _ => bail!("--json needs an object, for example '{{\"path\": \"a.wav\"}}'"),
            }
            continue;
        }
        let name = name.replace('-', "_");
        let is_text = command.takes_text(&name);
        let value = match serde_json::from_str(value) {
            Ok(parsed) if !is_text => parsed,
            _ => json!(value),
        };
        arguments.insert(name, value);
    }
    Ok(Value::Object(arguments))
}

fn overview() -> String {
    let mut text = String::from(
        "Soundify on the command line. If the app is open, the commands work on its sound.\n\n\
         soundify-cli <command> [--name value ...] [--json '{...}']\n\
         soundify-cli help <command>\n\
         soundify-cli mcp      server for AI assistants; for Claude Code:\n\
         \x20                     claude mcp add --scope user soundify -- soundify-cli mcp\n\n",
    );
    for command in COMMANDS {
        let first = command.description.split(". ").next().unwrap_or_default();
        text += &format!("{:18}{}\n", command.name, first.trim_end_matches('.'));
    }
    text
}
