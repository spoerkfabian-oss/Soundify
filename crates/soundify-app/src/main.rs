//! Soundify as a desktop app.

// No console window behind the app on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod midi_button;
mod sound;
mod update_window;

use app::App;
use eframe::egui;
use soundify_profiling::Recording;
use soundify_ui::EDITOR_SIZE;

/// In debug builds the audio callback ends the program if it allocates memory.
#[cfg(debug_assertions)]
#[global_allocator]
static ALLOCATOR: assert_no_alloc::AllocDisabler = assert_no_alloc::AllocDisabler;

fn main() -> eframe::Result {
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon-256.png"));
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Soundify")
        .with_app_id("soundify")
        .with_inner_size(EDITOR_SIZE)
        .with_min_inner_size(EDITOR_SIZE);
    // Without the icon the app works just as well.
    if let Ok(icon) = icon {
        viewport = viewport.with_icon(icon);
    }
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    let recording = start_recording();
    let result = eframe::run_native(
        "Soundify",
        options,
        Box::new(|cc| Ok(Box::new(App::new(&cc.egui_ctx)))),
    );
    if let Some(Err(problem)) = recording.map(Recording::finish) {
        eprintln!("{problem}");
    }
    result
}

/// `--profile live` or `--profile <file>` records for the Timesaver profiler. If that fails,
/// the app works as usual.
fn start_recording() -> Option<Recording> {
    let mut arguments = std::env::args().skip_while(|a| a != "--profile");
    arguments.next()?;
    let target = arguments.next().unwrap_or("live".into());
    match Recording::start(&target) {
        Ok(recording) => {
            soundify_profiling::register_thread("Window");
            Some(recording)
        }
        Err(problem) => {
            eprintln!("{problem}");
            None
        }
    }
}
