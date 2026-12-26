//! A menu for a choice from a long list.

use egui::Ui;
use soundify_model::{Choice, ParamAccess};

/// Shows the chosen name; a click opens the list.
pub fn choice_menu(ui: &mut Ui, params: &dyn ParamAccess, choice: &Choice, width: f32, hint: &str) {
    let chosen = choice.get(|id| params.get(id));
    egui::ComboBox::from_id_salt(choice.id())
        .selected_text(*choice.names().get(chosen).unwrap_or(&"?"))
        .width(width)
        .height(420.0)
        .show_ui(ui, |ui| {
            for (i, name) in choice.names().iter().enumerate() {
                if ui.selectable_label(i == chosen, *name).clicked() {
                    choice.set(params, i);
                }
            }
        })
        .response
        .on_hover_text(hint);
}
