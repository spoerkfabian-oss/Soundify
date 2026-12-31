//! Listens to all MIDI keyboards of the computer, also to those plugged in later.

use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use midir::{Ignore, MidiInput, MidiInputConnection, MidiInputPort};

const NAME: &str = "Soundify";
/// How often to look for new and vanished keyboards.
const LOOK_EVERY: Duration = Duration::from_secs(1);
/// The same on systems without MIDI, where every look fails.
const RETRY_EVERY: Duration = Duration::from_secs(30);

/// Names of the keyboards that were found.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MidiDevices {
    /// They can be played.
    pub open: Vec<String>,
    /// They cannot be opened, usually because another program uses them.
    pub refused: Vec<String>,
    /// The user does not want them.
    pub off: Vec<String>,
}

/// Keeps all MIDI keyboards open until it is dropped.
#[derive(Debug)]
pub struct MidiInputs {
    devices: Arc<Mutex<MidiDevices>>,
    /// Takes the names of unwanted keyboards. Closing this channel ends the thread.
    unwanted: Sender<Vec<String>>,
}

impl MidiInputs {
    /// Starts to listen to all but those named in `off`. `make` creates a receiver for each keyboard; it gets one message per
    /// call and is dropped when the keyboard vanishes.
    pub fn start<R>(off: Vec<String>, make: impl Fn() -> R + Send + 'static) -> Self
    where
        R: FnMut(&[u8]) + Send + 'static,
    {
        let devices = Arc::new(Mutex::new(MidiDevices::default()));
        let (unwanted, changes) = channel();
        let found = devices.clone();
        // An own thread: opening and closing a device can take a while.
        std::thread::spawn(move || {
            let mut listener = Listener {
                off,
                ..Listener::default()
            };
            loop {
                let pause = match listener.look(&make) {
                    Some(now) => {
                        *lock(&found) = now;
                        LOOK_EVERY
                    }
                    None => RETRY_EVERY,
                };
                match changes.recv_timeout(pause) {
                    Ok(off) => listener.off = off,
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            }
        });
        Self { devices, unwanted }
    }

    /// Closes these keyboards and opens all others.
    pub fn set_off(&self, names: Vec<String>) {
        // Fails only without the thread, and then there is nothing to close.
        let _ = self.unwanted.send(names);
    }

    /// The keyboards of the moment.
    pub fn devices(&self) -> MidiDevices {
        lock(&self.devices).clone()
    }
}

fn lock(devices: &Mutex<MidiDevices>) -> MutexGuard<'_, MidiDevices> {
    // Always replaced as a whole, so a panic elsewhere leaves nothing half done.
    devices.lock().unwrap_or_else(PoisonError::into_inner)
}

struct Open {
    id: String,
    name: String,
    _connection: MidiInputConnection<()>,
}

/// The state of the thread.
#[derive(Default)]
struct Listener {
    /// Only for looking; every connection has one of its own.
    looking: Option<MidiInput>,
    open: Vec<Open>,
    /// Names of those that stay closed.
    off: Vec<String>,
}

impl Listener {
    /// Closes vanished keyboards and opens new ones. `None` if the system has no MIDI.
    fn look<R>(&mut self, make: &impl Fn() -> R) -> Option<MidiDevices>
    where
        R: FnMut(&[u8]) + Send + 'static,
    {
        if self.looking.is_none() {
            self.looking = MidiInput::new(NAME).ok();
        }
        let looking = self.looking.as_ref()?;
        let ports: Vec<(String, String, MidiInputPort)> = looking
            .ports()
            .into_iter()
            // One that vanishes right now has no name any more.
            .filter_map(|p| {
                Some((
                    p.id(),
                    lasting_name(&looking.port_name(&p).ok()?).to_owned(),
                    p,
                ))
            })
            .filter(|(_, name, _)| is_keyboard(name))
            .collect();
        let (off, ports): (Vec<_>, Vec<_>) = ports
            .into_iter()
            .partition(|(_, name, _)| self.off.contains(name));
        // The name too: on Linux another device can get the number of the last one.
        self.open.retain(|o| {
            ports
                .iter()
                .any(|(id, name, _)| *id == o.id && *name == o.name)
        });
        let mut refused = Vec::new();
        for (id, name, port) in ports {
            if self.open.iter().any(|o| o.id == id) {
                continue;
            }
            match connect(&port, make()) {
                Some(connection) => self.open.push(Open {
                    id,
                    name,
                    _connection: connection,
                }),
                // Tried again at the next look.
                None => refused.push(name),
            }
        }
        Some(MidiDevices {
            open: self.open.iter().map(|o| o.name.clone()).collect(),
            refused,
            off: off.into_iter().map(|(_, name, _)| name).collect(),
        })
    }
}

/// Without the numbers at the end that Linux gives out anew each time ("Keys MIDI 1 24:0").
fn lasting_name(name: &str) -> &str {
    let numbers = |s: &str| {
        s.split_once(':').is_some_and(|(a, b)| {
            [a, b]
                .iter()
                .all(|n| !n.is_empty() && n.bytes().all(|c| c.is_ascii_digit()))
        })
    };
    match name.rsplit_once(' ') {
        Some((name, end)) if numbers(end) => name,
        _ => name,
    }
}

/// Linux offers a loop from MIDI output to input that is not a device.
fn is_keyboard(name: &str) -> bool {
    !name.contains("Midi Through")
}

fn connect<R>(port: &MidiInputPort, mut receiver: R) -> Option<MidiInputConnection<()>>
where
    R: FnMut(&[u8]) + Send + 'static,
{
    let mut input = MidiInput::new(NAME).ok()?;
    // SysEx, clock and active sensing.
    input.ignore(Ignore::All);
    input
        .connect(port, NAME, move |_, bytes, ()| receiver(bytes), ())
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_computer_without_midi_is_no_problem() {
        let inputs = MidiInputs::start(Vec::new(), || |_: &[u8]| {});
        inputs.set_off(vec!["Keys".into()]);
        std::thread::sleep(Duration::from_millis(100));
        let _ = inputs.devices();
    }

    #[test]
    fn a_name_stays_the_same_when_plugged_in_again() {
        assert_eq!(lasting_name("Keys:Keys MIDI 1 24:0"), "Keys:Keys MIDI 1");
        for name in ["Launchkey 49", "Keys 1:", "a:b", "", "Studio 4:x"] {
            assert_eq!(lasting_name(name), name);
        }
    }

    #[test]
    fn the_loop_of_linux_is_no_keyboard() {
        assert!(!is_keyboard("Midi Through:Midi Through Port-0 14:0"));
        assert!(is_keyboard("Launchkey Mini:Launchkey Mini MIDI 1 24:0"));
    }
}
