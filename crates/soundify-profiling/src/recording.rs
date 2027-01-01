//! Starting and finishing a recording.

use std::net::SocketAddr;
use std::path::Path;
use std::sync::{Mutex, PoisonError};

use trace_client::{Config, Handle, Session, ThreadScope};

/// For files and tests; [`Recording::live`] has the client's own size, 2 MB per thread.
/// Half a megabyte per thread is enough for a whole second of sound, and the buffer is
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
    /// Records for Timesaver on this computer. If it is installed but not open, its measuring is
    /// started in the background. The last 30 to 60 seconds also go into files, which stay only
    /// if the program crashes.
    pub fn live() -> Result<Self, String> {
        trace_client::enable_crash_memory();
        Self::new(Session::live().map_err(|e| cannot_wait(&e))?)
    }

    /// Waits for a viewer at another address and records while it is there. For tests: starts
    /// nothing.
    pub fn live_at(address: SocketAddr) -> Result<Self, String> {
        let session = Session::connect(address, CONFIG);
        Self::new(session.map_err(|e| cannot_wait(&e))?)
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

    /// Whether measurements are recorded now: for Timesaver, for the case of a crash or into a
    /// file.
    pub fn is_connected(&self) -> bool {
        self.0.handle().is_connected()
    }

    /// Whether the last seconds are kept for the case of a crash.
    pub fn keeps_crash_memory(&self) -> bool {
        self.0.handle().keeps_crash_memory()
    }

    /// Stops and writes the rest. Threads that have joined go on without being recorded.
    pub fn finish(self) -> Result<(), String> {
        set_handle(None);
        let result = self.0.finish();
        result.map_err(|e| format!("the recording is incomplete: {e}"))
    }
}

fn cannot_wait(problem: &dyn std::fmt::Display) -> String {
    format!("cannot wait for Timesaver: {problem}")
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
