//! Control of the running app by other programs on the same computer, such as `soundify-cli`.
//!
//! The app listens on a port that only this computer can reach and writes its number and a
//! random token into a file that only the user can read. A connection sends one line of JSON
//! with the token and gets one line back. The commands are few and small: read the sound,
//! change it, play notes. Everything with files happens in the other program.

mod control;
mod endpoint;
mod player;
mod server;

pub use control::{Control, Note, LONGEST_PHRASE, MOST_NOTES, TEMPO_RANGE};
pub use endpoint::{default_file, send, Endpoint, RemoteError};
pub use server::Server;
