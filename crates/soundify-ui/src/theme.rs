//! Colours and sizes.

use egui::{Color32, Context, CornerRadius, FontId, Stroke, Visuals};

/// Window background.
pub const BACKGROUND: Color32 = Color32::from_rgb(0x14, 0x16, 0x1b);
/// Sections.
pub const PANEL: Color32 = Color32::from_rgb(0x1f, 0x22, 0x2a);
/// Displays and other recessed areas.
pub const WELL: Color32 = Color32::from_rgb(0x0e, 0x10, 0x14);
/// Lines and unlit knob rings.
pub const LINE: Color32 = Color32::from_rgb(0x3a, 0x3f, 0x4b);
/// Values and headings.
pub const TEXT: Color32 = Color32::from_rgb(0xe6, 0xe9, 0xef);
/// Labels.
pub const TEXT_DIM: Color32 = Color32::from_rgb(0x9a, 0xa1, 0xb0);
/// Oscillator A.
pub const ACCENT_A: Color32 = Color32::from_rgb(0x3d, 0xd6, 0xc4);
/// Oscillator B.
pub const ACCENT_B: Color32 = Color32::from_rgb(0xff, 0x9f, 0x4a);
/// Oscillator C.
pub const ACCENT_C: Color32 = Color32::from_rgb(0x5f, 0xa8, 0xff);
/// Sub oscillator.
pub const ACCENT_SUB: Color32 = Color32::from_rgb(0xf2, 0x6d, 0x9b);
/// Noise source.
pub const ACCENT_NOISE: Color32 = Color32::from_rgb(0xc9, 0xd1, 0x5a);
/// The first filter.
pub const ACCENT_FILTER: Color32 = Color32::from_rgb(0x7f, 0xd9, 0x6a);
/// The filters.
pub const ACCENT_FILTERS: [Color32; 2] = [ACCENT_FILTER, Color32::from_rgb(0xc7, 0x8b, 0xf0)];
/// Arpeggiator.
pub const ACCENT_ARP: Color32 = Color32::from_rgb(0xf5, 0xd7, 0x6e);
/// Clip sequencer.
pub const ACCENT_CLIP: Color32 = Color32::from_rgb(0x4f, 0xd1, 0xc5);
/// Envelopes.
pub const ACCENT_ENV: Color32 = Color32::from_rgb(0x9d, 0x8c, 0xff);
/// LFOs.
pub const ACCENT_LFO: Color32 = Color32::from_rgb(0xff, 0xc8, 0x57);
/// Macro knobs.
pub const ACCENT_MACRO: Color32 = Color32::from_rgb(0xf0, 0x7a, 0x5a);
/// Everything that belongs to no section.
pub const ACCENT_MAIN: Color32 = Color32::from_rgb(0x6c, 0xb6, 0xff);
/// Clipping and errors.
pub const WARNING: Color32 = Color32::from_rgb(0xff, 0x5c, 0x5c);

/// Font of knob labels and values.
pub fn small_font() -> FontId {
    FontId::proportional(11.0)
}

/// Font of section titles.
pub fn title_font() -> FontId {
    FontId::proportional(14.0)
}

/// `color` with less opacity (0 to 1).
pub fn faded(color: Color32, opacity: f32) -> Color32 {
    color.gamma_multiply(opacity)
}

/// `color` with a little of another one in it: 0 none, 1 only the other one.
pub fn tinted(color: Color32, with: Color32, amount: f32) -> Color32 {
    color.lerp_to_gamma(with, amount)
}

/// Sets the look of all standard widgets. Call once when the window opens.
pub fn apply(ctx: &Context) {
    let mut v = Visuals::dark();
    v.panel_fill = BACKGROUND;
    v.window_fill = PANEL;
    v.window_stroke = Stroke::new(1.0_f32, LINE);
    v.override_text_color = Some(TEXT);
    v.selection.bg_fill = faded(ACCENT_MAIN, 0.4);
    for w in [
        &mut v.widgets.inactive,
        &mut v.widgets.hovered,
        &mut v.widgets.active,
        &mut v.widgets.open,
    ] {
        w.corner_radius = CornerRadius::same(4);
    }
    v.widgets.inactive.weak_bg_fill = Color32::from_rgb(0x2c, 0x30, 0x3a);
    v.widgets.hovered.weak_bg_fill = LINE;
    ctx.set_visuals(v);
}
