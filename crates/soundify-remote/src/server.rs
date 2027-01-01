//! The app's side of the connection.

use std::io::{ErrorKind, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::time::Instant;

use serde_json::{json, Value};

use crate::control::Control;
use crate::endpoint::{Endpoint, MAX_LINE, PATIENCE};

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
                soundify_profiling::register_thread("Remote control");
                // One after the other: every command is quick, and nobody can pile them up.
                for stream in listener.incoming().flatten() {
                    // The other side has gone away; the next one may do better.
                    let _ = answer(stream, &token, &control);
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

fn answer(mut stream: TcpStream, token: &str, control: &Control) -> std::io::Result<()> {
    stream.set_write_timeout(Some(PATIENCE))?;
    let line = read_line(&mut stream)?;
    // Not while it waits for the line.
    soundify_profiling::zone!("Remote command");
    let command: Value = serde_json::from_slice(&line).unwrap_or_default();
    let result = if command["token"].as_str() == Some(token) {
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
