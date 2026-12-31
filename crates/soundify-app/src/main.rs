//! Soundify as a desktop app.

// No console window behind the app on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod bounce;
mod last_sound;
mod midi_button;
mod monitor;
mod send_button;
mod settings_window;
mod sound;
mod update_window;
mod window_bar;

use app::{App, MIN_SIZE, WINDOW_SIZE};
use eframe::egui;
use soundify_services::settings::{default_file, Settings};

/// In debug builds the audio callback ends the program if it allocates memory.
#[cfg(debug_assertions)]
#[global_allocator]
static ALLOCATOR: assert_no_alloc::AllocDisabler = assert_no_alloc::AllocDisabler;

fn main() -> eframe::Result {
    let settings = default_file().map_or_else(Settings::default, |f| Settings::load(&f));
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon-256.png"));
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Soundify")
        .with_app_id("soundify")
        .with_decorations(settings.system_frame)
        .with_inner_size(settings.window.map_or(WINDOW_SIZE, |(x, y)| {
            egui::vec2(x as f32, y as f32).max(MIN_SIZE)
        }))
        .with_min_inner_size(MIN_SIZE);
    // Without the icon the app works just as well.
    if let Ok(icon) = icon {
        viewport = viewport.with_icon(icon);
    }
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    eframe::run_native(
        "Soundify",
        options,
        Box::new(|cc| Ok(Box::new(App::new(&cc.egui_ctx, settings)))),
    )
}
