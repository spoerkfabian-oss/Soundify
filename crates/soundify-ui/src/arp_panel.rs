//! The arpeggiator: its settings and the pattern of steps.

use egui::{pos2, vec2, Rect, Sense, Ui};
use soundify_dsp::ARP_STEPS;
use soundify_model::ParamId;

use crate::editor::{section, switch, title};
use crate::knob::knob;
use crate::mixer::toggle;
use crate::number::number;
use crate::sources::Sound;
use crate::theme;

const GAP: f32 = 6.0;

/// Draws the page with a fixed height.
pub fn arp_panel(ui: &mut Ui, sound: &Sound, height: f32) {
    let (params, p) = (sound.params, ParamId::arpeggiator());
    let on = params.get(p.enabled) >= 0.5;
    let accent = if on {
        theme::ACCENT_ARP
    } else {
        theme::TEXT_DIM
    };
    section(ui, |ui| {
        ui.set_height(height - 20.0);
        ui.horizontal(|ui| {
            switch(ui, params, p.enabled);
            title(ui, "ARPEGGIATOR", accent);
            ui.add_space(20.0);
            for id in [p.mode, p.rate, p.octaves, p.gate, p.swing, p.steps] {
                knob(ui, sound, id, accent);
            }
            ui.add_space(12.0);
            let hint = "Keys go on after you release them, until you press new ones";
            toggle(ui, params, p.hold, "HOLD", hint, theme::ACCENT_ARP);
        });
        ui.spacing_mut().item_spacing = vec2(GAP, GAP);
        let numbers = 22.0 + GAP;
        // The first picture of a window can be smaller than it.
        let size = vec2(
            ui.available_width().max(20.0),
            (ui.available_height() - numbers).max(20.0),
        );
        levels(ui, sound, size);
        let width = column(size.x);
        let used = params_steps(sound);
        ui.horizontal(|ui| {
            for (i, id) in p.transpose.into_iter().enumerate() {
                let accent = if i < used { accent } else { theme::TEXT_DIM };
                number(ui, sound, id, width, accent);
            }
        });
    });
}

fn column(width: f32) -> f32 {
    ((width + GAP) / ARP_STEPS as f32 - GAP).max(1.0)
}

/// Steps before the pattern starts again.
fn params_steps(sound: &Sound) -> usize {
    let id = ParamId::arpeggiator().steps;
    id.spec().curve.value(sound.params.get(id)) as usize
}

/// A bar for every step, to be painted with the mouse.
fn levels(ui: &mut Ui, sound: &Sound, size: egui::Vec2) {
    let (params, p) = (sound.params, ParamId::arpeggiator());
    let (rect, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
    let width = column(size.x);
    let area = rect.shrink2(vec2(0.0, 3.0));
    let step_at = |x: f32| {
        let i = ((x - rect.left()) / (width + GAP)).max(0.0) as usize;
        i.min(ARP_STEPS - 1)
    };
    let mouse = response.interact_pointer_pos();
    let painted = if response.double_clicked() {
        mouse.map(|m| (m, 1.0))
    } else if response.dragged() || response.clicked() {
        mouse.map(|m| {
            let level = (area.bottom() - m.y) / area.height().max(1.0);
            // The bottom is easy to hit: a rest.
            (m, if level < 0.04 { 0.0 } else { level.min(1.0) })
        })
    } else {
        None
    };
    if let Some((mouse, level)) = painted {
        // A fast movement leaves out no step.
        let from = mouse.x - response.drag_delta().x;
        let (a, b) = (step_at(from), step_at(mouse.x));
        for id in &p.levels[a.min(b)..=a.max(b)] {
            if params.get(*id) != level {
                params.change(*id, level);
            }
        }
    }
    let painter = ui.painter_at(rect);
    let (used, now) = (params_steps(sound), sound.shared.arp_step());
    for (i, id) in p.levels.into_iter().enumerate() {
        let x = rect.left() + i as f32 * (width + GAP);
        let whole = Rect::from_min_size(pos2(x, rect.top()), vec2(width, rect.height()));
        painter.rect_filled(whole, 4.0, theme::WELL);
        let color = if now == Some(i) {
            theme::TEXT
        } else if i >= used || params.get(p.enabled) < 0.5 {
            theme::faded(theme::TEXT_DIM, 0.4)
        } else {
            theme::ACCENT_ARP
        };
        let mut bar = whole.shrink(3.0);
        bar.min.y = bar.bottom() - params.get(id).clamp(0.0, 1.0) * bar.height();
        painter.rect_filled(bar, 3.0, color);
    }
    response.on_hover_text(
        "Loudness of every step: paint with the mouse, down to the bottom for a rest\n\
         The numbers below are semitones",
    );
}
