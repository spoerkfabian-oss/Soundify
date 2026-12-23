//! Input from MIDI keyboards.

use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use midir::{Ignore, MidiInput, MidiInputConnection};

/// Pause between looks for new and unplugged keyboards.
const LOOK_EVERY: Duration = Duration::from_secs(2);
/// Name of this program in the system's list of MIDI connections.
const CLIENT: &str = "Soundify";
/// Ports that every Linux system has and that are no keyboards.
const NO_KEYBOARDS: [&str; 2] = ["Midi Through", CLIENT];

/// What to do with MIDI input. Called on the system's MIDI threads.
pub trait MidiReceiver: Send + Sync + 'static {
    /// One complete message.
    fn message(&self, bytes: &[u8]);
    /// A keyboard was unplugged, so its keys will not be reported as released.
    fn disconnected(&self);
}

/// Listens to all MIDI keyboards, also to those connected later. Dropping it closes them.
pub struct MidiKeyboards {
    names: Arc<Mutex<Vec<String>>>,
    /// Closing this ends the thread.
    _stop: Sender<()>,
}

impl MidiKeyboards {
    /// Starts to listen, on a thread of its own because looking for devices can take long.
    pub fn listen(receiver: Arc<dyn MidiReceiver>) -> Self {
        let names = Arc::new(Mutex::new(Vec::new()));
        let (stop, stopped) = channel::<()>();
        let shown = names.clone();
        std::thread::spawn(move || {
            let mut open: Vec<Keyboard> = Vec::new();
            loop {
                look_for_keyboards(&mut open, &receiver);
                *shown.lock().unwrap_or_else(PoisonError::into_inner) =
                    open.iter().map(|k| k.name.clone()).collect();
                if stopped.recv_timeout(LOOK_EVERY) == Err(RecvTimeoutError::Disconnected) {
                    break;
                }
            }
            drop(open);
            receiver.disconnected();
        });
        Self { names, _stop: stop }
    }

    /// Names of the connected keyboards.
    pub fn names(&self) -> Vec<String> {
        self.names
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

struct Keyboard {
    id: String,
    name: String,
    _connection: MidiInputConnection<()>,
}

/// Closes keyboards that are gone and opens new ones. One that another program uses alone
/// is tried again next time.
fn look_for_keyboards(open: &mut Vec<Keyboard>, receiver: &Arc<dyn MidiReceiver>) {
    // Without MIDI in the system there are no keyboards.
    let Ok(input) = MidiInput::new(CLIENT) else {
        return;
    };
    let ports = input.ports();
    let before = open.len();
    open.retain(|k| ports.iter().any(|p| p.id() == k.id));
    if open.len() < before {
        receiver.disconnected();
    }
    for port in &ports {
        let id = port.id();
        let Ok(name) = input.port_name(port) else {
            continue;
        };
        let known = open.iter().any(|k| k.id == id);
        if known || NO_KEYBOARDS.iter().any(|n| name.starts_with(n)) {
            continue;
        }
        // Every connection uses up a client.
        let Ok(mut client) = MidiInput::new(CLIENT) else {
            continue;
        };
        client.ignore(Ignore::All);
        let receiver = receiver.clone();
        let connection = client.connect(
            port,
            "keyboard",
            move |_, bytes, _| receiver.message(bytes),
            (),
        );
        if let Ok(connection) = connection {
            open.push(Keyboard {
                id,
                name,
                _connection: connection,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};

    #[test]
    fn closing_reports_that_all_keys_are_up() {
        struct Closed(AtomicBool);
        impl MidiReceiver for Closed {
            fn message(&self, _bytes: &[u8]) {}
            fn disconnected(&self) {
                self.0.store(true, Ordering::Release);
            }
        }
        let closed = Arc::new(Closed(AtomicBool::new(false)));
        drop(MidiKeyboards::listen(closed.clone()));
        for _ in 0..500 {
            if closed.0.load(Ordering::Acquire) {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("nothing was reported");
    }
}
