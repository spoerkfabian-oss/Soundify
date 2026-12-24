//! Starting and finishing a recording.

use std::net::{Ipv4Addr, SocketAddr};
use std::path::Path;
use std::sync::{Mutex, PoisonError};

use trace_client::{Config, Handle, Session, ThreadScope, DEFAULT_PORT};

/// Half a megabyte per thread. That is enough for a whole second of sound, and the buffer is
/// emptied a hundred times in one.
const CONFIG: Config = Config {
    events_per_thread: 16_384,
};

/// Of the recording that runs. Never touched on the audio thread.
static HANDLE: Mutex<Option<Handle>> = Mutex::new(None);

fn set_handle(handle: Option<Handle>) {
    *HANDLE.lock().unwrap_or_else(PoisonError::into_inner) = handle;
}

fn handle() -> Option<Handle> {
    HANDLE
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
}

/// A running recording. There should be only one at a time. Threads join it after it has
/// started, through [`register_thread`] or [`prepare_thread`].
#[derive(Debug)]
pub struct Recording(Session);

impl Recording {
    /// Waits for Timesaver on this computer and records while it is open.
    pub fn live() -> Result<Self, String> {
        Self::live_at(SocketAddr::from((Ipv4Addr::LOCALHOST, DEFAULT_PORT)))
    }

    /// The same with another address.
    pub fn live_at(address: SocketAddr) -> Result<Self, String> {
        let session = Session::connect(address, CONFIG);
        Self::new(session.map_err(|e| format!("cannot wait for Timesaver: {e}"))?)
    }

    /// Records into a file, which is replaced.
    pub fn file(path: &Path) -> Result<Self, String> {
        let problem = |e: &dyn std::fmt::Display| format!("cannot record to {path:?}: {e}");
        let file = std::fs::File::create(path).map_err(|e| problem(&e))?;
        Self::new(Session::start_with(file, CONFIG).map_err(|e| problem(&e))?)
    }

    fn new(session: Session) -> Result<Self, String> {
        set_handle(Some(session.handle().clone()));
        Ok(Self(session))
    }

    /// Whether Timesaver takes the measurements now, or a file is written.
    pub fn is_connected(&self) -> bool {
        self.0.handle().is_connected()
    }

    /// Stops and writes the rest. Threads that have joined go on without being recorded.
    pub fn finish(self) -> Result<(), String> {
        set_handle(None);
        let result = self.0.finish();
        result.map_err(|e| format!("the recording is incomplete: {e}"))
    }
}

/// Lets the current thread record under `name`. Allocates, so this is not for audio threads.
pub fn register_thread(name: &str) {
    if let Some(handle) = handle() {
        handle.register_thread(name);
    }
}

/// For a thread that the system starts, such as the one for sound: prepare this before, and
/// call [`ThreadToken::enter`] at the start of every callback.
pub fn prepare_thread(name: &str) -> ThreadToken {
    ThreadToken(handle().map(|h| h.prepare_thread(name)))
}

/// The place where a thread records. Dropping it frees memory. It belongs to the recording that
/// ran when it was made.
#[derive(Debug)]
pub struct ThreadToken(Option<trace_client::ThreadToken>);

impl ThreadToken {
    /// Records until the result is dropped. Real-time safe.
    #[inline]
    pub fn enter(&mut self) -> Option<ThreadScope<'_>> {
        self.0.as_mut().map(trace_client::ThreadToken::enter)
    }
}
