//! Records the engine as the app does.

use std::sync::Arc;

use assert_no_alloc::{assert_no_alloc, AllocDisabler};
use soundify_model::{patch, Instrument, SharedState};
use soundify_profiling::{frame_mark, register_thread, zone, Recording};

/// Ends the program at an allocation inside `assert_no_alloc`.
#[global_allocator]
static ALLOCATOR: AllocDisabler = AllocDisabler;

#[test]
fn the_engine_is_recorded_without_allocations() {
    let file = std::env::temp_dir().join(format!("soundify-{}.trace", std::process::id()));
    let recording = Recording::start(file.to_str().unwrap()).unwrap();
    let mut instrument = Instrument::new(48_000.0, Arc::new(SharedState::default()));
    register_thread("Audio");
    let (mut left, mut right) = ([0.0; 256], [0.0; 256]);
    assert_no_alloc(|| {
        for note in 0..100 {
            register_thread("Audio");
            zone!("Block");
            instrument.begin_block(patch(|id| id.spec().default), true);
            instrument.note_on(note, 1.0);
            instrument.process(&mut left, &mut right);
            frame_mark!("Blocks");
        }
    });
    recording.finish().unwrap();
    let trace = std::fs::read(&file).unwrap();
    std::fs::remove_file(&file).unwrap();
    // 100 blocks with 8 control blocks each, and at least two events for every one.
    assert!(trace.len() > 2_000, "{} bytes", trace.len());
}
