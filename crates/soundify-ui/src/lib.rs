//! The interface of Soundify. App and plugin show the same [`Editor`]; it changes sounds
//! only through [`ParamAccess`](soundify_model::ParamAccess).

pub use egui;

mod arp_panel;
mod book;
mod choice_menu;
mod clip_ideas;
mod clip_panel;
mod editor;
mod effects_panel;
mod envelope_view;
mod filter_panel;
mod instrument_panel;
mod keyboard;
mod knob;
mod knob_menu;
mod lfo_view;
mod macro_field;
mod matrix_panel;
mod meter;
mod mixer;
mod number;
mod piano_roll;
mod preset_panel;
mod room_menu;
mod sample_panel;
mod scope_view;
mod sources;
mod table_editor;
pub mod theme;
mod wave_view;

pub use editor::{Editor, EDITOR_SIZE, FREE_PLACE};
