//! Where the running app can be reached, and sending it a command.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::{json, Value};

/// Longest line either side accepts. Two full own wavetables take 700 kB.
pub(crate) const MAX_LINE: u64 = 4_000_000;

/// How long each side waits for the other. Building a wavetable takes some milliseconds.
pub(crate) const PATIENCE: Duration = Duration::from_secs(5);

/// Overrides [`default_file`], for tests and for several apps at the same time.
const FILE_VARIABLE: &str = "SOUNDIFY_REMOTE_FILE";

/// Why a command did not work.
#[derive(Debug, thiserror::Error)]
pub enum RemoteError {
    /// No app, or one started with `--no-remote`.
    #[error("Soundify is not running")]
    NotRunning,
    /// The connection broke.
    #[error("Soundify does not answer: {0}")]
    Io(#[from] std::io::Error),
    /// The app refused the command.
    #[error("{0}")]
    Refused(String),
}

/// Port and token of a running app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Endpoint {
    pub(crate) port: u16,
    pub(crate) token: String,
}

/// The file in which the app writes its [`Endpoint`]: in a folder of this user only.
pub fn default_file() -> PathBuf {
    let folder = |name| {
        std::env::var_os(name)
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
    };
    if let Some(file) = folder(FILE_VARIABLE) {
        return file;
    }
    let base = if cfg!(windows) {
        folder("LOCALAPPDATA")
    } else {
        folder("XDG_CACHE_HOME").or_else(|| folder("HOME").map(|home| home.join(".cache")))
    };
    // Without a home folder: a name that says nothing about the user, and `write` refuses
    // to reuse a file that somebody else has put there.
    base.unwrap_or_else(std::env::temp_dir)
        .join("soundify")
        .join("remote.json")
}

impl Endpoint {
    /// The app that has written `file`, if there is one.
    pub fn read(file: &Path) -> Option<Self> {
        // Opening a pipe would wait for somebody who writes.
        if !std::fs::metadata(file).ok()?.is_file() {
            return None;
        }
        let value: Value = {
            let file = std::fs::File::open(file).ok()?;
            serde_json::from_reader(BufReader::new(file.take(MAX_LINE))).ok()?
        };
        Some(Self {
            port: u16::try_from(value["port"].as_u64()?).ok()?,
            token: value["token"].as_str()?.to_owned(),
        })
    }

    /// Writes the file so that only this user can read it, and never half of it.
    pub(crate) fn write(&self, file: &Path) -> std::io::Result<()> {
        if let Some(folder) = file.parent() {
            std::fs::create_dir_all(folder)?;
        }
        let new = file.with_extension(format!("{}.new", std::process::id()));
        // A leftover of a crashed program with the same number.
        let _ = std::fs::remove_file(&new);
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let text = json!({"port": self.port, "token": self.token}).to_string();
        options.open(&new)?.write_all(text.as_bytes())?;
        std::fs::rename(&new, file)
    }
}

/// Sends `command` to the app that has written `file` and returns its answer.
pub fn send(file: &Path, mut command: Value) -> Result<Value, RemoteError> {
    let endpoint = Endpoint::read(file).ok_or(RemoteError::NotRunning)?;
    let address = SocketAddr::from((Ipv4Addr::LOCALHOST, endpoint.port));
    // The file of a crashed app stays behind: then nobody listens there.
    let mut stream =
        TcpStream::connect_timeout(&address, PATIENCE).map_err(|_| RemoteError::NotRunning)?;
    stream.set_read_timeout(Some(PATIENCE))?;
    stream.set_write_timeout(Some(PATIENCE))?;
    command["token"] = endpoint.token.into();
    stream.write_all(format!("{command}\n").as_bytes())?;
    let mut line = String::new();
    BufReader::new(stream).take(MAX_LINE).read_line(&mut line)?;
    let answer: Value = serde_json::from_str(&line)
        .map_err(|_| std::io::Error::from(std::io::ErrorKind::InvalidData))?;
    match answer["error"].as_str() {
        Some(problem) => Err(RemoteError::Refused(problem.into())),
        None => Ok(answer),
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn a_pipe_instead_of_the_file_is_not_waited_for() {
        let pipe = std::env::temp_dir().join(format!("soundify-endpoint-{}", std::process::id()));
        let made = std::process::Command::new("mkfifo").arg(&pipe).status();
        assert!(made.unwrap().success());
        let (sender, done) = std::sync::mpsc::channel();
        let file = pipe.clone();
        std::thread::spawn(move || sender.send(Endpoint::read(&file)));
        assert_eq!(done.recv_timeout(Duration::from_secs(10)), Ok(None));
        std::fs::remove_file(&pipe).unwrap();
    }
}
