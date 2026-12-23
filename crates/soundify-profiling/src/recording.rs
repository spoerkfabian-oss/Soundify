//! Starting and finishing a recording.

use std::cell::Cell;
use std::sync::OnceLock;

use trace_client::{Handle, Session};

static HANDLE: OnceLock<Handle> = OnceLock::new();

thread_local! {
    static REGISTERED: Cell<bool> = const { Cell::new(false) };
}

/// A running recording.
#[derive(Debug)]
pub struct Recording(Session);

impl Recording {
    /// `target` is `live` for the window of Timesaver on this computer, or the file to write.
    /// Works once per start of the program.
    pub fn start(target: &str) -> Result<Self, String> {
        let session = match target {
            "live" => Session::live(),
            file => Session::start(file),
        };
        let session = session.map_err(|e| format!("cannot record to {target}: {e}"))?;
        HANDLE.get_or_init(|| session.handle().clone());
        Ok(Self(session))
    }

    /// Writes the rest.
    pub fn finish(self) -> Result<(), String> {
        let result = self.0.finish();
        result.map_err(|e| format!("the recording is incomplete: {e}"))
    }
}

/// Lets this thread record under `name`. The first call on a thread allocates its buffer, all
/// others do nothing. So it may be called at the start of every audio block.
#[inline]
pub fn register_thread(name: &str) {
    if REGISTERED.get() {
        return;
    }
    if let Some(handle) = HANDLE.get() {
        handle.register_thread(name);
        REGISTERED.set(true);
    }
}
