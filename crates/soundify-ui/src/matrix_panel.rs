//! The page with all assignments.

use egui::Ui;
use soundify_dsp::{ModSource, CHAIN_NAMES, MAX_ROUTES};
use soundify_model::{source_name, ParamId};

use crate::editor::section;
use crate::sources::{edit_assignment, edit_details, remove, replace, Sound};

/// The modulation matrix.
#[derive(Debug, Default)]
pub struct MatrixPanel {
    /// Source for the next row.
    source: Option<ModSource>,
}

impl MatrixPanel {
    /// Draws the list with a fixed height.
    pub fn show(&mut self, ui: &mut Ui, sound: &Sound, height: f32) {
        section(ui, |ui| {
            ui.set_height(height - 20.0);
            self.content(ui, sound);
        });
    }

    fn content(&mut self, ui: &mut Ui, sound: &Sound) {
        let matrix = sound.shared.matrix();
        if sound.assignments.is_empty() {
            ui.label("Nothing is assigned yet. Drag ENV, LFO, a macro or another source onto a knob, or add it here.");
        }
        egui::ScrollArea::vertical()
            .max_height(ui.available_height() - 44.0)
            .show(ui, |ui| {
                for (place, a) in sound.assignments.iter().enumerate() {
                    let mut new = *a;
                    ui.push_id(place, |ui| {
                        ui.horizontal(|ui| {
                            edit_assignment(ui, &mut new);
                            edit_details(ui, &mut new);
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
    let mut section = |ui: &mut Ui, group: &str, title: &str| {
        ui.menu_button(title, |ui| {
            for target in targets.iter().filter(|t| t.spec().group == group) {
                if ui.button(&target.spec().name).clicked() {
                    chosen = Some(*target);
                    ui.close_menu();
                }
            }
        });
    };
    // The effects of FX 1 and FX 2 would make the list three times as long.
    let sides = &CHAIN_NAMES[1..];
    for group in groups
        .iter()
        .filter(|g| !sides.iter().any(|s| g.starts_with(s)))
    {
        section(ui, group, group);
    }
    for side in sides {
        ui.menu_button(*side, |ui| {
            for group in groups.iter().filter(|g| g.starts_with(side)) {
                let title = group.strip_prefix(side).unwrap_or(group).trim_start();
                section(ui, group, if title.is_empty() { "Level" } else { title });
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
