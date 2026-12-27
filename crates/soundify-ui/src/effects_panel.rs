//! The effects: a list to switch and reorder them, and the knobs of those that are on.

use egui::{pos2, vec2, Align2, Color32, CursorIcon, Rect, RichText, Sense, Ui};
use soundify_dsp::{EffectSettings, EFFECTS, EFFECT_NAMES};
use soundify_model::{patch, Format, ParamAccess, ParamId, SharedState};

use crate::knob::{knob, KNOB_WIDTH};
use crate::room_menu::RoomMenu;
use crate::sources::Sound;
use crate::theme;

const LIST_WIDTH: f32 = 176.0;
const ROW_GAP: f32 = 3.0;
/// Width of the place that switches an effect on.
const SWITCH_WIDTH: f32 = 30.0;
/// Width of a menu among the knobs.
const MENU_WIDTH: f32 = 84.0;
/// Colours of the effects, by their number.
const COLORS: [Color32; EFFECTS] = [
    theme::ACCENT_A,
    theme::ACCENT_MACRO,
    theme::ACCENT_SUB,
    theme::ACCENT_ENV,
    theme::ACCENT_B,
    theme::ACCENT_MAIN,
    theme::ACCENT_NOISE,
    theme::ACCENT_FILTER,
    theme::ACCENT_LFO,
    theme::ACCENT_C,
    theme::ACCENT_ARP,
    theme::ACCENT_A,
];
/// The effect with the menu of rooms.
const CONVOLVER: usize = 11;

/// What the panel remembers.
#[derive(Debug, Default)]
pub struct EffectsPanel {
    /// The effect that is being dragged.
    dragged: Option<usize>,
    room: RoomMenu,
}

impl EffectsPanel {
    /// Takes over a file that has been read. Call in every picture.
    pub fn take_file(&mut self, ui: &Ui, shared: &SharedState) {
        self.room.take_file(ui, shared);
    }

    /// Draws list and knobs with a fixed height.
    pub fn show(&mut self, ui: &mut Ui, sound: &Sound, height: f32) {
        let effects = patch(|id| sound.params.get(id)).effects;
        ui.horizontal_top(|ui| {
            self.list(ui, sound.params, &effects, height);
            let size = vec2(ui.available_width(), height);
            let layout = egui::Layout::top_down(egui::Align::Min);
            ui.allocate_ui_with_layout(size, layout, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink(false)
                    .max_height(height)
                    // Dragging belongs to the knobs.
                    .drag_to_scroll(false)
                    .show(ui, |ui| knobs(ui, sound, &effects, &mut self.room));
            });
        });
    }

    /// The effects from the first to the last. Dragging changes the order.
    fn list(
        &mut self,
        ui: &mut Ui,
        params: &dyn ParamAccess,
        effects: &EffectSettings,
        height: f32,
    ) {
        let (rect, _) = ui.allocate_exact_size(vec2(LIST_WIDTH, height), Sense::hover());
        let count = EFFECTS as f32;
        let row_height = (height + ROW_GAP) / count - ROW_GAP;
        let row = |place: usize| {
            let top = rect.top() + place as f32 * (row_height + ROW_GAP);
            Rect::from_min_size(pos2(rect.left(), top), vec2(LIST_WIDTH, row_height))
        };
        for (place, which) in effects.order.into_iter().enumerate() {
            let Some(name) = EFFECT_NAMES.get(which) else {
                continue;
            };
            let rect = row(place);
            let id = ui.id().with(("effect", which));
            let response = ui.interact(rect, id, Sense::click_and_drag());
            let on = effects.enabled[which];
            if response.clicked() {
                switch(params, which, !on);
            }
            if response.drag_started() {
                self.dragged = Some(which);
            }
            let held = self.dragged == Some(which);
            paint_row(
                ui,
                rect,
                name,
                COLORS[which],
                on,
                held || response.hovered(),
            );
            response
                .on_hover_cursor(CursorIcon::Grab)
                .on_hover_text("Click: on or off\nDrag up or down: change the order");
        }
        let Some(dragged) = self.dragged else {
            return;
        };
        if !ui.input(|i| i.pointer.primary_down()) {
            self.dragged = None;
            return;
        }
        ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
        if let Some(pointer) = ui.ctx().pointer_latest_pos() {
            let place = ((pointer.y - rect.top()) / (row_height + ROW_GAP)).max(0.0) as usize;
            let order = moved(effects.order, dragged, place);
            if order != effects.order {
                for (place, which) in order.into_iter().enumerate() {
                    let id = ParamId::effect_place(place);
                    let position = id.spec().curve.position(which as f32);
                    if params.get(id) != position {
                        params.change(id, position);
                    }
                }
            }
        }
    }
}

/// The order with one effect moved to another place.
fn moved(order: [usize; EFFECTS], which: usize, place: usize) -> [usize; EFFECTS] {
    let mut new = order;
    if let Some(from) = order.iter().position(|e| *e == which) {
        let to = place.min(EFFECTS - 1);
        if from < to {
            new[from..=to].rotate_left(1);
        } else {
            new[to..=from].rotate_right(1);
        }
    }
    new
}

fn switch(params: &dyn ParamAccess, which: usize, on: bool) {
    if let Some(id) = ParamId::effect(which).next() {
        params.change(id, if on { 1.0 } else { 0.0 });
    }
}

fn paint_row(ui: &Ui, rect: Rect, name: &str, color: Color32, on: bool, active: bool) {
    let painter = ui.painter();
    let fill = if active { theme::LINE } else { theme::PANEL };
    painter.rect_filled(rect, 5.0, fill);
    let lamp = pos2(rect.left() + SWITCH_WIDTH / 2.0, rect.center().y);
    painter.circle_filled(lamp, 5.0, if on { color } else { theme::WELL });
    painter.text(
        pos2(rect.left() + SWITCH_WIDTH, rect.center().y),
        Align2::LEFT_CENTER,
        name,
        theme::title_font(),
        if on { color } else { theme::TEXT_DIM },
    );
    // A grip, so that people see that the row can be moved.
    for (x, y) in [
        (0.0, -4.0),
        (0.0, 0.0),
        (0.0, 4.0),
        (4.0, -4.0),
        (4.0, 0.0),
        (4.0, 4.0),
    ] {
        let dot = pos2(rect.right() - 16.0 + x, rect.center().y + y);
        painter.circle_filled(dot, 1.0, theme::TEXT_DIM);
    }
}

/// One section per effect that is on, in their order.
fn knobs(ui: &mut Ui, sound: &Sound, effects: &EffectSettings, room: &mut RoomMenu) {
    let mut any = false;
    for which in effects.order {
        if effects.enabled.get(which) != Some(&true) {
            continue;
        }
        any = true;
        section(ui, sound, effects, which, room);
    }
    if !any {
        ui.add_space(24.0);
        ui.vertical_centered(|ui| {
            let text = "Click an effect on the left to switch it on";
            ui.label(RichText::new(text).color(theme::TEXT_DIM));
        });
    }
}

fn section(
    ui: &mut Ui,
    sound: &Sound,
    effects: &EffectSettings,
    which: usize,
    room: &mut RoomMenu,
) {
    let color = COLORS[which];
    crate::editor::section(ui, |ui| {
        ui.horizontal(|ui| {
            let layout = egui::Layout::top_down(egui::Align::Min);
            ui.allocate_ui_with_layout(vec2(92.0, 74.0), layout, |ui| {
                ui.set_width(92.0);
                crate::editor::title(ui, EFFECT_NAMES[which], color);
                for id in ParamId::effect(which).skip(1) {
                    if id.spec().format == Format::Switch {
                        toggle(ui, sound.params, id, color);
                    }
                }
            });
            let shown = ParamId::effect(which).skip(1);
            let shown = shown.filter(|id| id.spec().format != Format::Switch);
            let shown: Vec<_> = shown.filter(|id| id.is_shown(effects)).collect();
            if which == CONVOLVER {
                room.show(ui, sound.shared);
            }
            // Long rows move a little closer together.
            let gap = (ui.available_width() / shown.len().max(1) as f32 - KNOB_WIDTH - 6.0)
                .clamp(0.0, 14.0);
            ui.spacing_mut().item_spacing.x = gap;
            for id in shown {
                match id.spec().format {
                    // A knob would have empty places at its end.
                    Format::Choice(names) if has_room(id, names) => {
                        choose(ui, sound.params, id, names);
                    }
                    _ => {
                        knob(ui, sound, id, color);
                    }
                }
            }
        });
    });
}

/// Whether the range of a choice keeps places for later names.
fn has_room(id: ParamId, names: &[&str]) -> bool {
    let steps = id.spec().curve.step_count().unwrap_or(0);
    steps as usize >= names.len()
}

/// A menu as wide as a knob, with its name below.
fn choose(ui: &mut Ui, params: &dyn ParamAccess, id: ParamId, names: &[&str]) {
    let spec = id.spec();
    let layout = egui::Layout::top_down(egui::Align::Center);
    ui.allocate_ui_with_layout(vec2(MENU_WIDTH, 74.0), layout, |ui| {
        ui.set_width(MENU_WIDTH);
        ui.add_space(12.0);
        let small = |text: &str| RichText::new(text).font(theme::small_font());
        egui::ComboBox::from_id_salt(&spec.key)
            .selected_text(small(&spec.text(params.get(id))))
            .width(MENU_WIDTH)
            .show_ui(ui, |ui| {
                let chosen = spec.text(params.get(id));
                for (i, name) in names.iter().enumerate() {
                    if ui.selectable_label(chosen == *name, *name).clicked() {
                        params.change(id, spec.curve.position(i as f32));
                    }
                }
            });
        ui.label(small(spec.label).color(theme::TEXT_DIM));
    });
}

fn toggle(ui: &mut Ui, params: &dyn ParamAccess, id: ParamId, color: Color32) {
    let on = params.get(id) >= 0.5;
    let text = RichText::new(id.spec().label)
        .font(theme::small_font())
        .color(if on {
            theme::BACKGROUND
        } else {
            theme::TEXT_DIM
        });
    let button = egui::Button::new(text)
        .fill(if on { color } else { theme::WELL })
        .min_size(vec2(56.0, 22.0));
    if ui.add(button).on_hover_text(&id.spec().name).clicked() {
        params.change(id, if on { 0.0 } else { 1.0 });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dragging_moves_one_effect_and_keeps_the_others_in_order() {
        let start: [usize; EFFECTS] = std::array::from_fn(|i| i);
        assert_eq!(moved(start, 1, 3), [0, 2, 3, 1, 4, 5, 6, 7, 8, 9, 10, 11]);
        assert_eq!(moved(start, 7, 0), [7, 0, 1, 2, 3, 4, 5, 6, 8, 9, 10, 11]);
        assert_eq!(moved(start, 0, 99), [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 0]);
        assert_eq!(moved(start, 4, 4), start);
    }
}
