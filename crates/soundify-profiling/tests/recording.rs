//! Records the engine as the app does.

use std::io::Read;
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use assert_no_alloc::{assert_no_alloc, AllocDisabler};
use soundify_model::{Instrument, SharedState};
use soundify_profiling::{
    frame_mark, prepare_thread, register_thread, set_program, zone, Recording, ThreadToken,
};

/// Ends the program at an allocation inside `assert_no_alloc`.
#[global_allocator]
static ALLOCATOR: AllocDisabler = AllocDisabler;

/// Only one recording at a time.
static ONE: Mutex<()> = Mutex::new(());

/// Some blocks of sound on a new thread, as the system would start it.
fn play(mut token: ThreadToken) -> ThreadToken {
    let mut instrument = Instrument::new(48_000.0, Arc::new(SharedState::default()));
    let sound = std::thread::spawn(move || {
        let (mut left, mut right) = ([0.0; 256], [0.0; 256]);
        assert_no_alloc(|| {
            for note in 0..100 {
                let _scope = token.enter();
                zone!("Block");
                instrument.begin_block(|id| id.spec().default, None, true);
                instrument.note_on(note, 1.0);
                instrument.process(&mut left, &mut right);
                frame_mark!("Blocks");
            }
        });
        token
    });
    sound.join().unwrap()
}

#[test]
fn the_engine_is_recorded_without_allocations() {
    let _one = ONE.lock().unwrap();
    let file = std::env::temp_dir().join(format!("soundify-{}.trace", std::process::id()));
    set_program("Soundify", "build-7");
    let recording = Recording::file(&file).unwrap();
    assert!(recording.is_connected());
    let token = play(prepare_thread("Audio"));
    recording.finish().unwrap();
    // Switched off while the sound goes on, and a thread that comes later.
    play(token);
    play(prepare_thread("Audio"));
    let trace = std::fs::read(&file).unwrap();
    std::fs::remove_file(&file).unwrap();
    // Timesaver shows whose numbers these are.
    for text in [&b"Soundify"[..], b"build-7"] {
        assert!(trace.windows(text.len()).any(|t| t == text));
    }
    // 100 blocks with 8 control blocks each, and at least two events for every one.
    assert!(trace.len() > 2_000, "{} bytes", trace.len());
}

#[test]
fn a_background_job_shows_its_name_and_step() {
    let _one = ONE.lock().unwrap();
    let file = std::env::temp_dir().join(format!("soundify-job-{}.trace", std::process::id()));
    let recording = Recording::file(&file).unwrap();
    let job = std::thread::spawn(|| {
        register_thread("A job");
        zone!("A step");
    });
    job.join().unwrap();
    recording.finish().unwrap();
    let trace = std::fs::read(&file).unwrap();
    std::fs::remove_file(&file).unwrap();
    for text in [&b"A job"[..], b"A step"] {
        assert!(trace.windows(text.len()).any(|t| t == text));
    }
}

#[test]
fn a_viewer_that_comes_later_gets_the_measurements() {
    let _one = ONE.lock().unwrap();
    // A free port that nobody listens at yet.
    let address = {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.local_addr().unwrap()
    };
    let recording = Recording::live_at(address).unwrap();
    let token = play(prepare_thread("Audio"));
    assert!(!recording.is_connected());

    let viewer = TcpListener::bind(address).unwrap();
    let (mut stream, _) = viewer.accept().unwrap();
    let start = Instant::now();
    while !recording.is_connected() {
        assert!(start.elapsed() < Duration::from_secs(5));
        std::thread::sleep(Duration::from_millis(5));
    }
    play(token);
    let reader = std::thread::spawn(move || {
        let mut trace = Vec::new();
        stream.read_to_end(&mut trace).map(|_| trace)
    });
    recording.finish().unwrap();
    let trace = reader.join().unwrap().unwrap();
    assert!(trace.len() > 2_000, "{} bytes", trace.len());
}
