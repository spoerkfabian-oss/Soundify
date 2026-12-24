//! The window with all assignments.

use egui::{Context, RichText, Ui};
use soundify_dsp::{ModSource, MAX_ROUTES};
use soundify_model::{source_name, ParamId};

use crate::sources::{edit_assignment, remove, replace, Sound};
use crate::theme;

/// The modulation matrix.
#[derive(Debug, Default)]
pub struct MatrixWindow {
    open: bool,
    /// Source for the next row.
    source: Option<ModSource>,
}

impl MatrixWindow {
    #[cfg(test)]
    pub fn opened() -> Self {
        Self {
            open: true,
            source: Some(ModSource::Note),
        }
    }

    /// The button that opens and closes the window.
    pub fn button(&mut self, ui: &mut Ui, sound: &Sound) {
        let count = sound.assignments.len();
        let text = if count == 0 {
            "Matrix".to_owned()
        } else {
            format!("Matrix ({count})")
        };
        let text = RichText::new(text).font(theme::small_font());
        let button = ui.selectable_label(self.open, text);
        if button.on_hover_text("All assignments in a list").clicked() {
            self.open = !self.open;
        }
    }

    /// Draws the window if it is open.
    pub fn show(&mut self, ctx: &Context, sound: &Sound) {
        let mut open = self.open;
        egui::Window::new("Modulation matrix")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_pos([330.0, 120.0])
            .show(ctx, |ui| self.content(ui, sound));
        self.open = open;
    }

    fn content(&mut self, ui: &mut Ui, sound: &Sound) {
        ui.set_width(520.0);
        let matrix = sound.shared.matrix();
        if sound.assignments.is_empty() {
            ui.label("Nothing is assigned yet. Drag ENV, LFO, a macro or another source onto a knob, or add it here.");
        }
        egui::ScrollArea::vertical()
            .max_height(360.0)
            .show(ui, |ui| {
                for (place, a) in sound.assignments.iter().enumerate() {
                    let mut new = *a;
                    ui.horizontal(|ui| {
                        edit_assignment(ui, &mut new);
                        if ui.button("✖").on_hover_text("Remove").clicked() {
                            matrix.edit(|all| remove(all, place));
                            return;
                        }
                        choose_target(ui, place, &mut new.target);
                        // The same pair twice would only add up.
                        let taken = new.target != a.target
                            && sound
                                .assigned(new.target)
                                .any(|(_, other)| other.source == new.source);
                        if new != *a && !taken {
                            matrix.edit(|all| replace(all, place, new));
                        }
                    });
                }
            });
        ui.separator();
        ui.add_enabled_ui(sound.assignments.len() < MAX_ROUTES, |ui| {
            ui.horizontal(|ui| {
                ui.label("Add");
                let source = self.source.map_or("Source".to_owned(), source_name);
                egui::ComboBox::from_id_salt("new source")
                    .selected_text(source)
                    .show_ui(ui, |ui| {
                        for source in ModSource::all() {
                            let name = source_name(source);
                            ui.selectable_value(&mut self.source, Some(source), name);
                        }
                    });
                let Some(source) = self.source else {
                    return;
                };
                let mut target = None;
                ui.menu_button("to knob …", |ui| target = target_menu(ui));
                if let Some(target) = target {
                    matrix.assign(source, target);
                    self.source = None;
                }
            });
        });
    }
}

fn choose_target(ui: &mut Ui, place: usize, target: &mut ParamId) {
    ui.push_id(place, |ui| {
        ui.menu_button(&target.spec().name, |ui| {
            if let Some(chosen) = target_menu(ui) {
                *target = chosen;
            }
        });
    });
}

/// All knobs that can be moved, by section.
fn target_menu(ui: &mut Ui) -> Option<ParamId> {
    let mut chosen = None;
    let mut groups: Vec<&str> = Vec::new();
    let targets: Vec<ParamId> = ParamId::all().filter(|t| t.part().is_some()).collect();
    for target in &targets {
        if !groups.contains(&target.spec().group) {
            groups.push(target.spec().group);
        }
    }
    for group in groups {
        ui.menu_button(group, |ui| {
            for target in targets.iter().filter(|t| t.spec().group == group) {
                if ui.button(&target.spec().name).clicked() {
                    chosen = Some(*target);
                    ui.close_menu();
                }
            }
        });
    }
    chosen
}

#[cfg(test)]
mod tests {
    use super::*;
    use soundify_model::Assignment;

    #[test]
    fn rows_that_vanished_are_left_alone() {
        let a = Assignment::new(ModSource::Note, ParamId::FILTER_CUTOFF);
        let mut all = vec![a];
        remove(&mut all, 3);
        replace(&mut all, 3, a);
        assert_eq!(all, [a]);
        remove(&mut all, 0);
        assert!(all.is_empty());
    }
}
