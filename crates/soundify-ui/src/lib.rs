//! The interface of Soundify. App and plugin show the same [`Editor`]; it changes sounds
//! only through [`ParamAccess`](soundify_model::ParamAccess).

pub use egui;

mod editor;
mod envelope_view;
mod filter_panel;
mod keyboard;
mod knob;
mod meter;
mod table_editor;
pub mod theme;
mod wave_view;

pub use editor::{Editor, EDITOR_SIZE};
