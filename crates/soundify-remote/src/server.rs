//! The app's side of the connection.

use std::io::{ErrorKind, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Instant;

use serde_json::{json, Value};
use soundify_profiling::ThreadToken;

use crate::control::Control;
use crate::endpoint::{Endpoint, MAX_LINE, PATIENCE};

/// Connections at the same time. Those beyond it are closed at once.
const MOST_CONNECTIONS: usize = 64;

/// Takes commands as long as it exists.
#[derive(Debug)]
pub struct Server {
    file: PathBuf,
    endpoint: Endpoint,
}

impl Server {
    /// Opens a port for this computer only and announces it in `file`.
    pub fn start(file: &Path, control: Control) -> std::io::Result<Self> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let mut random = [0; 32];
        getrandom::fill(&mut random).map_err(std::io::Error::other)?;
        let endpoint = Endpoint {
            port: listener.local_addr()?.port(),
            token: random.iter().map(|b| format!("{b:02x}")).collect(),
        };
        endpoint.write(file)?;
        let token = endpoint.token.clone();
        std::thread::Builder::new()
            .name("remote".into())
            .spawn(move || {
                // The threads come and go, but are recorded as one.
                let record = soundify_profiling::prepare_thread("Remote control");
                let control = Arc::new(Mutex::new((control, record)));
                let token = Arc::new(token);
                // What one of them holds is gone when its thread ends, however it ends.
                let open = Arc::new(());
                for stream in listener.incoming().flatten() {
                    // One that says nothing must not make the others wait, and nobody can
                    // pile them up.
                    if Arc::strong_count(&open) > MOST_CONNECTIONS {
                        continue;
                    }
                    let (token, control, open) = (token.clone(), control.clone(), open.clone());
                    // Without a thread the other side sees that the connection is closed.
                    let _ = std::thread::Builder::new()
                        .name("remote command".into())
                        .spawn(move || {
                            let _open = open;
                            // The other side has gone away; the next one may do better.
                            let _ = answer(stream, &token, &control);
                        });
                }
            })?;
        Ok(Self {
            file: file.to_owned(),
            endpoint,
        })
    }
}

impl Server {
    /// Call now and then: announces this app again after another one, opened later, has
    /// closed and taken the file with it.
    pub fn keep_announced(&self) {
        if !self.file.exists() {
            // Tried again the next time.
            let _ = self.endpoint.write(&self.file);
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        // An app started later has put its own number there.
        if Endpoint::read(&self.file).as_ref() == Some(&self.endpoint) {
            let _ = std::fs::remove_file(&self.file);
        }
    }
}

fn answer(
    mut stream: TcpStream,
    token: &str,
    control: &Mutex<(Control, ThreadToken)>,
) -> std::io::Result<()> {
    stream.set_write_timeout(Some(PATIENCE))?;
    let line = read_line(&mut stream)?;
    let command: Value = serde_json::from_slice(&line).unwrap_or_default();
    let result = if command["token"].as_str() == Some(token) {
        // One command after the other.
        let mut control = control.lock().unwrap_or_else(PoisonError::into_inner);
        let (control, record) = &mut *control;
        let _recorded = record.enter();
        soundify_profiling::zone!("Remote command");
        control.run(&command)
    } else {
        Err("wrong token".into())
    };
    let answer = result.unwrap_or_else(|problem| json!({ "error": problem }));
    stream.write_all(format!("{answer}\n").as_bytes())
}

/// Reads up to the end of the line. All of it must arrive within [`PATIENCE`], or somebody
/// who sends it drop by drop would keep the others waiting.
fn read_line(stream: &mut TcpStream) -> std::io::Result<Vec<u8>> {
    let start = Instant::now();
    let (mut line, mut part) = (Vec::new(), [0; 16_384]);
    while line.last() != Some(&b'\n') {
        let left = PATIENCE.saturating_sub(start.elapsed());
        if left.is_zero() || line.len() as u64 > MAX_LINE {
            return Err(ErrorKind::TimedOut.into());
        }
        stream.set_read_timeout(Some(left))?;
        match stream.read(&mut part)? {
            0 => break,
            n => line.extend(&part[..n]),
        }
    }
    Ok(line)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::endpoint::send;
    use soundify_model::{ParamStore, SharedState};

    #[test]
    fn silent_connections_do_not_make_others_wait() {
        let folder = std::env::temp_dir().join(format!("soundify-silent-{}", std::process::id()));
        let file = folder.join("remote.json");
        let sound = (Arc::<ParamStore>::default(), Arc::<SharedState>::default());
        let server = Server::start(&file, Control::new(sound.0, sound.1)).unwrap();
        let connect = || TcpStream::connect((Ipv4Addr::LOCALHOST, server.endpoint.port)).unwrap();
        let silent: Vec<_> = (0..10).map(|_| connect()).collect();
        let start = Instant::now();
        send(&file, json!({"cmd": "get"})).unwrap();
        assert!(start.elapsed() < PATIENCE / 2);
        // More than it takes: the last one is closed without an answer, and when they are
        // gone, it works again.
        let many: Vec<_> = (0..MOST_CONNECTIONS + 10).map(|_| connect()).collect();
        let mut last = many.last().unwrap();
        last.set_read_timeout(Some(PATIENCE / 2)).unwrap();
        assert!(matches!(last.read(&mut [0]), Ok(0)));
        drop((silent, many));
        let works = || send(&file, json!({"cmd": "get"})).is_ok();
        while !works() {
            assert!(start.elapsed() < 2 * PATIENCE);
        }
        drop(server);
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
