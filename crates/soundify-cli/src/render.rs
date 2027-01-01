//! Plays a sound into memory, with the same engine as the app.

use std::sync::Arc;

use anyhow::{ensure, Result};
use soundify_model::{patch, Instrument, ParamId, SharedState};
use soundify_remote::Note;

use crate::session::Sound;

/// Sample rate of rendered files.
pub const RATE: u32 = 48_000;
/// Notes start on multiples of this many samples.
const BLOCK: usize = 32;
/// The engine fades an own wavetable in at its first use; this many blocks later it is there.
const WARM_UP: usize = 300;

/// Left and right.
pub struct Stereo {
    /// Left samples.
    pub left: Vec<f32>,
    /// Right samples, as many.
    pub right: Vec<f32>,
}

/// Renders `seconds` of the notes.
pub fn render(sound: &Sound, notes: &[Note], seconds: f32) -> Result<Stereo> {
    let recorded = patch(|id| sound.position(id));
    ensure!(
        recorded
            .oscillators
            .iter()
            .all(|o| !o.enabled || o.kind == 0),
        "an oscillator plays a recording: that works in the app and the plugin, not here yet"
    );
    let shared = Arc::new(SharedState::default());
    for which in 0..sound.tables.len() {
        let table = sound.table(which)?.map(Arc::new);
        shared.own_tables().set(which, table);
    }
    shared.matrix().load(sound.matrix.as_deref())?;
    shared.set_tempo(sound.tempo);
    let clips = shared.clips().load(sound.clips.as_deref());
    if sound.position(ParamId::sequencer().enabled) >= 0.5 {
        clips?;
    }
    let mut instrument = Instrument::new(RATE as f32, shared);
    let position = |id| sound.position(id);
    for _ in 0..WARM_UP {
        instrument.begin_block(position, None, false);
        instrument.process(&mut [0.0; BLOCK], &mut [0.0; BLOCK]);
    }
    let block = |time: f32| (time * RATE as f32 / BLOCK as f32).round() as usize;
    // Block, 0 for up and 1 for down, note. Keys come up before others go down.
    let mut events: Vec<(usize, u8, Note)> = notes
        .iter()
        .flat_map(|n| {
            let start = block(n.start);
            let end = block(n.start + n.length).max(start + 1);
            [(start, 1, *n), (end, 0, *n)]
        })
        .collect();
    events.sort_by_key(|(block, down, note)| (*block, *down, note.key));
    let mut events = events.into_iter().peekable();

    let blocks = block(seconds).max(1);
    let mut left = vec![0.0; blocks * BLOCK];
    let mut right = left.clone();
    let pairs = left.chunks_mut(BLOCK).zip(right.chunks_mut(BLOCK));
    for (i, (left, right)) in pairs.enumerate() {
        instrument.begin_block(position, None, false);
        while let Some((_, down, note)) = events.next_if(|e| e.0 <= i) {
            if down == 1 {
                instrument.note_on(note.key, note.velocity);
            } else {
                instrument.note_off(note.key);
            }
        }
        instrument.process(left, right);
    }
    Ok(Stereo { left, right })
}
