//! The effects: a list to switch and reorder them, and the knobs of those that are on.

use egui::{pos2, vec2, Align2, Color32, CursorIcon, Rect, RichText, Sense, Ui};
use soundify_dsp::{EffectSettings, CHAINS, CHAIN_NAMES, EFFECTS, EFFECT_NAMES, SPLIT_MODES};
use soundify_model::{patch, Format, ParamAccess, ParamId, SharedState};

use crate::knob::{knob, KNOB_WIDTH};
use crate::number::number;
use crate::room_menu::RoomMenu;
use crate::sources::{light_up_for, Sound};
use crate::theme;

const LIST_WIDTH: f32 = 176.0;
const ROW_GAP: f32 = 3.0;
/// Height of the line with the chains, and the space around it.
const CHAIN_HEIGHT: f32 = 24.0;
const CHAIN_GAP: f32 = 4.0;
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
    /// The chain that is shown.
    chain: usize,
    room: RoomMenu,
}

impl EffectsPanel {
    /// Takes over a file that has been read. Call in every picture.
    pub fn take_file(&mut self, ui: &Ui, shared: &SharedState) {
        self.room.take_file(ui, shared);
    }

    /// Draws list and knobs with a fixed height.
    pub fn show(&mut self, ui: &mut Ui, sound: &Sound, height: f32) {
        let patch = patch(|id| sound.params.get(id));
        let effects = match self.chain.checked_sub(1) {
            Some(side) => patch.side_chains[side].effects,
            None => patch.effects,
        };
        ui.horizontal_top(|ui| {
            let layout = egui::Layout::top_down(egui::Align::Min);
            ui.allocate_ui_with_layout(vec2(LIST_WIDTH, height), layout, |ui| {
                ui.spacing_mut().item_spacing = vec2(CHAIN_GAP, CHAIN_GAP);
                self.chains(ui, sound);
                let rest = height - CHAIN_HEIGHT - CHAIN_GAP;
                self.list(ui, sound, &effects, rest);
            });
            let size = vec2(ui.available_width(), height);
            let layout = egui::Layout::top_down(egui::Align::Min);
            ui.allocate_ui_with_layout(size, layout, |ui| {
                chain_settings(ui, sound, self.chain, patch.split.mode);
                let height = height - CHAIN_HEIGHT - ui.spacing().item_spacing.y;
                egui::ScrollArea::vertical()
                    .auto_shrink(false)
                    .max_height(height)
                    // Dragging belongs to the knobs.
                    .drag_to_scroll(false)
                    .show(ui, |ui| {
                        knobs(ui, sound, self.chain, &effects, &mut self.room)
                    });
            });
        });
    }

    /// The buttons that choose the chain.
    fn chains(&mut self, ui: &mut Ui, sound: &Sound) {
        ui.horizontal(|ui| {
            for (chain, name) in CHAIN_NAMES.iter().enumerate() {
                let chosen = self.chain == chain;
                let gaps = (CHAINS - 1) as f32 * CHAIN_GAP;
                let width = (LIST_WIDTH - gaps) / CHAINS as f32;
                let button = egui::Button::new(RichText::new(*name).font(theme::small_font()))
                    .selected(chosen)
                    .min_size(vec2(width, CHAIN_HEIGHT));
                let hint = if chain == 0 {
                    "The effects that everything goes through"
                } else {
                    "Effects of their own, for sources that the page MIX sends here, or \
                     for parts of the main sound (SPLIT)"
                };
                let button = ui.add(button);
                if !chosen {
                    light_up_for(ui, button.rect, sound, |id| {
                        id.chain_and_effect().is_some_and(|(c, _)| c == chain)
                    });
                }
                if button.on_hover_text(hint).clicked() {
                    self.chain = chain;
                    self.dragged = None;
                }
            }
        });
    }

    /// The effects from the first to the last. Dragging changes the order.
    fn list(&mut self, ui: &mut Ui, sound: &Sound, effects: &EffectSettings, height: f32) {
        let (params, chain) = (sound.params, self.chain);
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
                switch(params, chain, which, !on);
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
            if !on {
                // Its knobs only come when it is switched on.
                light_up_for(ui, rect, sound, |id| {
                    id.chain_and_effect() == Some((chain, Some(which)))
                });
            }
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
                    let id = ParamId::effect_place(chain, place);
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

fn switch(params: &dyn ParamAccess, chain: usize, which: usize, on: bool) {
    if let Some(id) = ParamId::effect(chain, which).next() {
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

/// A line with the settings of the chain itself: the splitter in front of the main chain, level
/// and way of the others.
fn chain_settings(ui: &mut Ui, sound: &Sound, chain: usize, split: usize) {
    let line = vec2(ui.available_width(), CHAIN_HEIGHT);
    let layout = egui::Layout::left_to_right(egui::Align::Center);
    ui.allocate_ui_with_layout(line, layout, |ui| {
        let small = |text: &str| RichText::new(text).font(theme::small_font());
        let Some([level, into_main]) = ParamId::chain_end(chain) else {
            let accent = theme::ACCENT_MAIN;
            ui.label(small("SPLIT").color(theme::TEXT_DIM));
            menu(ui, sound.params, ParamId::SPLIT_MODE, &SPLIT_MODES, 120.0).on_hover_text(
                "Shares the sound between the chains: the first part stays in Main, the second \
                 goes to FX 1, the third to FX 2",
            );
            // Two bands meet at one place, three at two.
            let bands = [split == 1 || split == 2, split == 2];
            for (id, _) in ParamId::SPLIT_HERTZ.into_iter().zip(bands).filter(|b| b.1) {
                number(ui, sound, id, 110.0, accent);
            }
            if split > 0 {
                let parts = [
                    "",
                    "HIGH in FX 1",
                    "MID in FX 1, HIGH in FX 2",
                    "SIDE in FX 1",
                ];
                let text = parts.get(split).copied().unwrap_or_default();
                ui.label(small(text).color(theme::TEXT_DIM));
            }
            return;
        };
        number(ui, sound, level, 110.0, theme::ACCENT_MAIN);
        toggle(ui, sound.params, into_main, theme::ACCENT_MAIN);
        let text = if sound.params.get(into_main) >= 0.5 {
            "Then through the effects of Main"
        } else {
            "Past the effects of Main"
        };
        ui.label(small(text).color(theme::TEXT_DIM));
    });
}

/// One section per effect that is on, in their order.
fn knobs(ui: &mut Ui, sound: &Sound, chain: usize, effects: &EffectSettings, room: &mut RoomMenu) {
    let mut any = false;
    for which in effects.order {
        if effects.enabled.get(which) != Some(&true) {
            continue;
        }
        any = true;
        section(ui, sound, effects, (chain, which), room);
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
    (chain, which): (usize, usize),
    room: &mut RoomMenu,
) {
    let color = COLORS[which];
    crate::editor::section(ui, |ui| {
        ui.horizontal(|ui| {
            let layout = egui::Layout::top_down(egui::Align::Min);
            ui.allocate_ui_with_layout(vec2(92.0, 74.0), layout, |ui| {
                ui.set_width(92.0);
                crate::editor::title(ui, EFFECT_NAMES[which], color);
                for id in ParamId::effect(chain, which).skip(1) {
                    if id.spec().format == Format::Switch {
                        toggle(ui, sound.params, id, color);
                    }
                }
            });
            let shown = ParamId::effect(chain, which).skip(1);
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
        menu(ui, params, id, names, MENU_WIDTH);
        let label = RichText::new(spec.label).font(theme::small_font());
        ui.label(label.color(theme::TEXT_DIM));
    });
}

/// The menu of a parameter with names.
pub(crate) fn menu(
    ui: &mut Ui,
    params: &dyn ParamAccess,
    id: ParamId,
    names: &[&str],
    width: f32,
) -> egui::Response {
    let spec = id.spec();
    let chosen = spec.text(params.get(id));
    let text = RichText::new(&chosen).font(theme::small_font());
    let menu = egui::ComboBox::from_id_salt(&spec.key)
        .selected_text(text)
        .width(width);
    let shown = menu.show_ui(ui, |ui| {
        for (i, name) in names.iter().enumerate() {
            if ui.selectable_label(chosen == *name, *name).clicked() {
                params.change(id, spec.curve.position(i as f32));
            }
        }
    });
    shown.response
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
