//! A server for the Model Context Protocol: JSON-RPC 2.0 on standard input and output, one
//! message per line.

use std::io::{BufRead, Read, Write};

use anyhow::Result;
use base64::{prelude::BASE64_STANDARD, Engine as _};
use serde_json::{json, Value};

use crate::commands::COMMANDS;
use crate::session::Session;

/// Versions of the protocol that work the same for what this server does, newest first.
const PROTOCOLS: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

/// Far more than the largest useful one, a wavetable as numbers.
const LONGEST_MESSAGE: u64 = 32_000_000;

const INSTRUCTIONS: &str = "Soundify is a wavetable synthesizer. If its app is open, these \
    tools change the sound the person hears there; otherwise they work on a sound of this \
    session (open_app takes it along). Start with get_sound and list_parameters. After a \
    change, use render to check the result: it returns loudness, partials and a picture. \
    play lets the person hear it. The app has no undo for parameters and does not save its \
    sound: keep what get_sound returned, set_sound brings the parameters back and set_modulation the modulation. If an own wavetable is replaced, the answer names a file with the old one for load_wavetable.";

/// Answers messages until the other side closes the connection.
pub fn serve(session: &mut Session) -> Result<()> {
    let mut output = std::io::stdout().lock();
    let mut input = std::io::stdin().lock();
    while let Some(line) = next_line(&mut input, LONGEST_MESSAGE)? {
        let answer = match line {
            Line::TooLong => refusal(Value::Null, -32600, "the message is too long"),
            Line::Text(line) if line.trim().is_empty() => continue,
            Line::Text(line) => answer(session, &line),
        };
        if let Some(answer) = answer {
            writeln!(output, "{answer}")?;
            output.flush()?;
        }
    }
    Ok(())
}

enum Line {
    Text(String),
    TooLong,
}

/// The next line; `None` at the end. One with more than `most` bytes is skipped.
fn next_line(input: &mut impl BufRead, most: u64) -> std::io::Result<Option<Line>> {
    let mut bytes = Vec::new();
    if input.take(most).read_until(b'\n', &mut bytes)? == 0 {
        return Ok(None);
    }
    if bytes.len() as u64 == most && !bytes.ends_with(b"\n") {
        input.skip_until(b'\n')?;
        return Ok(Some(Line::TooLong));
    }
    // Broken letters must not end the server: at worst the message is refused.
    Ok(Some(Line::Text(
        String::from_utf8_lossy(&bytes).into_owned(),
    )))
}

fn refusal(id: Value, code: i32, message: &str) -> Option<Value> {
    Some(json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}}))
}

/// The answer to one message; `None` if it wants none.
fn answer(session: &mut Session, line: &str) -> Option<Value> {
    let error = |id, code, message: String| refusal(id, code, &message);
    let Ok(message) = serde_json::from_str::<Value>(line) else {
        return error(Value::Null, -32700, "not JSON".into());
    };
    let Some(method) = message["method"].as_str() else {
        // An answer to a question that this server never asks, or nonsense.
        let is_answer = message["result"].is_object() || message["error"].is_object();
        return match is_answer {
            true => None,
            false => error(Value::Null, -32600, "not a request".into()),
        };
    };
    let id = message.get("id")?.clone();
    let result = match method {
        "initialize" => initialize(&message["params"]),
        "ping" => json!({}),
        "tools/list" => json!({"tools": COMMANDS.iter().map(tool).collect::<Vec<_>>()}),
        "tools/call" => {
            let name = message["params"]["name"].as_str().unwrap_or_default();
            let Some(command) = COMMANDS.iter().find(|c| c.name == name) else {
                return error(id, -32602, format!("there is no tool '{name}'"));
            };
            let arguments = match &message["params"]["arguments"] {
                Value::Null => json!({}),
                given => given.clone(),
            };
            // A refusal is a result: the assistant shall read it and do better.
            match command.run(session, &arguments) {
                Ok(done) => {
                    let mut content = vec![json!({"type": "text", "text": done.data.to_string()})];
                    content.extend(done.picture.map(|png| {
                        json!({"type": "image", "mimeType": "image/png", "data": BASE64_STANDARD.encode(png)})
                    }));
                    json!({"content": content, "isError": false})
                }
                Err(problem) => json!({
                    "content": [{"type": "text", "text": format!("{problem:#}")}],
                    "isError": true
                }),
            }
        }
        _ => return error(id, -32601, format!("unknown method '{method}'")),
    };
    Some(json!({"jsonrpc": "2.0", "id": id, "result": result}))
}

fn initialize(params: &Value) -> Value {
    let wanted = params["protocolVersion"].as_str();
    let protocol = PROTOCOLS
        .into_iter()
        .find(|p| Some(*p) == wanted)
        .unwrap_or(PROTOCOLS[0]);
    json!({
        "protocolVersion": protocol,
        "capabilities": {"tools": {}},
        "serverInfo": {"name": "soundify", "version": env!("CARGO_PKG_VERSION")},
        "instructions": INSTRUCTIONS,
    })
}

fn tool(command: &crate::commands::Command) -> Value {
    json!({
        "name": command.name,
        "description": command.description,
        "inputSchema": command.schema(),
        "annotations": {"readOnlyHint": command.read_only, "openWorldHint": false},
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session() -> Session {
        Session::new("/no/such/file".into(), true)
    }

    fn ask(session: &mut Session, method: &str, params: Value) -> Value {
        let message = json!({"jsonrpc": "2.0", "id": 7, "method": method, "params": params});
        answer(session, &message.to_string()).unwrap()
    }

    #[test]
    fn a_conversation_changes_and_checks_the_sound() {
        let mut s = session();
        let hello = ask(
            &mut s,
            "initialize",
            json!({"protocolVersion": "2025-03-26"}),
        );
        assert_eq!(hello["result"]["protocolVersion"], "2025-03-26");
        assert_eq!(
            answer(&mut s, r#"{"method":"notifications/initialized"}"#),
            None
        );
        let tools = ask(&mut s, "tools/list", json!({}));
        assert_eq!(
            tools["result"]["tools"].as_array().unwrap().len(),
            COMMANDS.len()
        );
        let mut call = |name: &str, arguments: Value| {
            ask(
                &mut s,
                "tools/call",
                json!({"name": name, "arguments": arguments}),
            )["result"]
                .clone()
        };
        let set = call(
            "set_parameters",
            json!({"parameters": {"osc_a_level": "-6 dB"}}),
        );
        assert_eq!(set["isError"], false, "{set}");
        let sound = call("get_sound", json!({}));
        assert!(
            sound["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("-6.0 dB"),
            "{sound}"
        );
        let rendered = call("render", json!({}));
        assert_eq!(rendered["content"][1]["mimeType"], "image/png");
        assert_eq!(call("play", json!({}))["isError"], true); // no app, no loudspeakers
    }

    #[test]
    fn a_message_that_is_too_long_is_skipped() {
        let mut input = &b"12345678\n1234\n123456789012345678901234567890\nab\nend"[..];
        let mut lines = Vec::new();
        while let Some(line) = next_line(&mut input, 10).unwrap() {
            lines.push(match line {
                Line::Text(text) => text.trim().to_owned(),
                Line::TooLong => "-".into(),
            });
        }
        assert_eq!(lines, ["12345678", "1234", "-", "ab", "end"]);
    }

    #[test]
    fn nonsense_gets_an_answer() {
        let mut s = session();
        for (line, code) in [
            ("{broken", -32700),
            ("[1]", -32600),
            (r#"{"id":1,"method":"nothing"}"#, -32601),
            (r#"{"id":1,"method":"tools/call"}"#, -32602),
        ] {
            assert_eq!(
                answer(&mut s, line).unwrap()["error"]["code"],
                code,
                "{line}"
            );
        }
        let wrong = json!({"name": "get_sound", "arguments": [1]});
        assert_eq!(ask(&mut s, "tools/call", wrong)["result"]["isError"], true);
    }
}
