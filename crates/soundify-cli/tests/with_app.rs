//! The program together with a running app, here without its window.

use std::process::{Command, Output};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use soundify_model::{Instrument, ParamAccess, ParamId, ParamStore, SharedState};
use soundify_remote::{send, Control, RemoteError, Server};

struct App {
    params: Arc<ParamStore>,
    shared: Arc<SharedState>,
    file: std::path::PathBuf,
    server: Option<Server>,
}

impl App {
    fn start(name: &str) -> Self {
        let folder = std::env::temp_dir().join(format!("soundify-app-{}", std::process::id()));
        let file = folder.join(format!("{name}.json"));
        let params = Arc::new(ParamStore::default());
        let shared = Arc::new(SharedState::default());
        let control = Control::new(params.clone(), shared.clone());
        let server = Some(Server::start(&file, control).unwrap());
        Self {
            params,
            shared,
            file,
            server,
        }
    }

    fn cli(&self, arguments: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_soundify-cli"))
            .args(arguments)
            .env("SOUNDIFY_REMOTE_FILE", &self.file)
            .output()
            .unwrap()
    }

    fn answer(&self, arguments: &[&str]) -> Value {
        let output = self.cli(arguments);
        let problem = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{problem}");
        serde_json::from_slice(&output.stdout).unwrap()
    }
}

#[test]
fn the_command_line_changes_the_sound_of_the_app() {
    let mut app = App::start("changes");
    assert_eq!(app.answer(&["get-state"])["app_open"], true);
    app.answer(&["set_parameters", "--parameters", r#"{"master": "-12 dB"}"#]);
    let text = ParamId::MASTER.spec().text(app.params.get(ParamId::MASTER));
    assert_eq!(text, "-12.0 dB");
    let frames = r#"[{"harmonics": [1, 1]}]"#;
    app.answer(&[
        "make_wavetable",
        "--oscillator",
        "B",
        "--name",
        "7",
        "--frames",
        frames,
    ]);
    assert_eq!(app.shared.own_tables().get(1).unwrap().name(), "7");

    app.answer(&[
        "set_modulation",
        "--assignments",
        r#"[{"source": "lfo_1", "target": "master"}]"#,
    ]);
    assert_eq!(app.shared.matrix().assignments().len(), 1);

    // After the app has closed, a change is refused instead of getting lost.
    app.server = None;
    assert!(!app.file.exists());
    assert_eq!(app.answer(&["get_state"])["app_open"], false);
    let refused = app.cli(&["set_parameters", "--parameters", r#"{"master": "-6 dB"}"#]);
    assert!(!refused.status.success() && refused.stdout.is_empty());
}

#[test]
fn notes_sound_in_the_app_and_stop() {
    let app = App::start("notes");
    let mut instrument = Instrument::new(48_000.0, app.shared.clone());
    let mut wait_for = |voices: bool| {
        let start = Instant::now();
        while (app.shared.voices() > 0) != voices {
            assert!(start.elapsed() < Duration::from_secs(10));
            instrument.begin_block(|id| app.params.get(id), None, true);
            instrument.process(&mut [0.0; 256], &mut [0.0; 256]);
            std::thread::sleep(Duration::from_millis(1));
        }
    };
    app.answer(&[
        "play",
        "--notes",
        r#"[{"key": "C4", "length": 60}, {"key": "E4", "length": 60}]"#,
    ]);
    wait_for(true);
    app.answer(&["stop"]);
    wait_for(false);
}

#[test]
fn an_older_window_is_found_again_after_a_newer_one_has_closed() {
    let app = App::start("two");
    let newer = App::start("two");
    drop(newer.server);
    assert_eq!(app.answer(&["get_state"])["app_open"], false);
    app.server.as_ref().unwrap().keep_announced();
    assert_eq!(app.answer(&["get_state"])["app_open"], true);
}

#[test]
fn the_server_survives_broken_letters() {
    use std::io::Write;
    let mut server = Command::new(env!("CARGO_BIN_EXE_soundify-cli"))
        .arg("mcp")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = server.stdin.take().unwrap();
    input
        .write_all(b"\xff\n{\"id\":1,\"method\":\"ping\"}\n")
        .unwrap();
    drop(input);
    let output = server.wait_with_output().unwrap();
    let answers = String::from_utf8(output.stdout).unwrap();
    assert_eq!(answers.lines().count(), 2, "{answers}");
    assert!(answers.contains("\"id\":1") && output.status.success());
}

#[test]
fn only_who_can_read_the_file_gets_in() {
    let app = App::start("token");
    let text = std::fs::read_to_string(&app.file).unwrap();
    let mut endpoint: Value = serde_json::from_str(&text).unwrap();
    endpoint["token"] = json!("0".repeat(64));
    let forged = app.file.with_extension("forged");
    std::fs::write(&forged, endpoint.to_string()).unwrap();
    let refused = send(&forged, json!({"cmd": "get"}));
    assert!(
        matches!(refused, Err(RemoteError::Refused(_))),
        "{refused:?}"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&app.file).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
}

#[test]
fn commands_that_make_no_sense_change_nothing() {
    let app = App::start("nonsense");
    for command in [
        json!({"cmd": "dance"}),
        json!({"cmd": "set"}),
        json!({"cmd": "set", "params": {"master": 0.5, "nothing": 0.5}}),
        json!({"cmd": "set", "params": {"master": 7}}),
        json!({"cmd": "set_table", "oscillator": 2, "table": "x"}),
        json!({"cmd": "set_table", "oscillator": 0, "table": "x"}),
        json!({"cmd": "play", "notes": [{"key": 200, "start": 0, "length": 1, "velocity": 1}]}),
        json!({"cmd": "play", "notes": [{"key": 60, "start": -1, "length": 1, "velocity": 1}]}),
    ] {
        let refused = send(&app.file, command.clone());
        assert!(matches!(refused, Err(RemoteError::Refused(_))), "{command}");
    }
    let master = ParamId::MASTER;
    assert_eq!(app.params.get(master), master.spec().default);
    assert!(app.shared.own_tables().get(0).is_none());
}
