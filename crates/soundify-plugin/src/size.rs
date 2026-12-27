//! How large the plugin's window is. Its content can only be drawn larger or smaller when it
//! opens, so a new size waits for that.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Once;

use nih_plug::nih_error;
use nih_plug_egui::egui::{self, Context};
use soundify_files::settings_folder;
use soundify_ui::{theme, FREE_PLACE};

/// The sizes to choose from, in percent.
const SIZES: [u32; 7] = [60, 75, 100, 125, 150, 175, 200];
const USUAL: u32 = 100;
/// Holds the number. It belongs to the computer and its screen, not to a project.
const FILE: &str = "plugin-window-percent.txt";

/// For all windows of this DAW.
static CHOSEN: AtomicU32 = AtomicU32::new(USUAL);

/// The size for the next window, in percent.
fn chosen() -> u32 {
    static READ: Once = Once::new();
    READ.call_once(|| {
        let text = settings_folder().and_then(|f| std::fs::read_to_string(f.join(FILE)).ok());
        CHOSEN.store(parse(&text.unwrap_or_default()), Ordering::Relaxed);
    });
    CHOSEN.load(Ordering::Relaxed)
}

fn parse(text: &str) -> u32 {
    let number = text.trim().parse().unwrap_or(USUAL);
    number.clamp(SIZES[0], SIZES[SIZES.len() - 1])
}

fn choose(percent: u32) {
    CHOSEN.store(percent, Ordering::Relaxed);
    let Some(folder) = settings_folder() else {
        return;
    };
    let write = || {
        std::fs::create_dir_all(&folder)?;
        std::fs::write(folder.join(FILE), percent.to_string())
    };
    if let Err(e) = write() {
        nih_error!("{FILE}: {e}");
    }
}

/// The size of one plugin's window.
#[derive(Debug, Default)]
pub struct WindowSize {
    /// Percent of the open window; 0 if it is closed.
    open: AtomicU32,
}

impl WindowSize {
    /// The window opens. Returns its size (1 is the usual one), which stays until it closes.
    pub fn open(&self) -> f32 {
        self.open.store(chosen(), Ordering::Relaxed);
        self.factor()
    }

    /// The window is closed.
    pub fn close(&self) {
        self.open.store(0, Ordering::Relaxed);
    }

    /// Size of the open window, or of the next one.
    pub fn factor(&self) -> f32 {
        let percent = match self.open.load(Ordering::Relaxed) {
            0 => chosen(),
            open => open,
        };
        percent as f32 / 100.0
    }

    /// Draws the menu. It stands at the upper left: there a window that is larger than the
    /// screen still shows it.
    pub fn menu(&self, ctx: &Context) {
        let area = egui::Area::new("window size".into());
        area.fixed_pos(FREE_PLACE).show(ctx, |ui| {
            let next = chosen();
            let menu = ui.menu_button("🔍", |ui| {
                ui.set_min_width(130.0);
                ui.label("Window size");
                for percent in SIZES {
                    let text = format!("{percent} %");
                    if ui.selectable_label(percent == next, text).clicked() {
                        choose(percent);
                    }
                }
                if next as f32 / 100.0 != self.factor() {
                    ui.colored_label(theme::ACCENT_LFO, "Close and open\nthe window");
                }
            });
            let hint = format!("Window size: {:.0} %", 100.0 * self.factor());
            menu.response.on_hover_text(hint);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_damaged_file_gives_a_usable_size() {
        for (text, percent) in [
            ("150", 150),
            (" 75\n", 75),
            ("", 100),
            ("big", 100),
            ("-3", 100),
            ("0", 60),
            ("99999", 200),
        ] {
            assert_eq!(parse(text), percent, "{text:?}");
        }
    }
}
