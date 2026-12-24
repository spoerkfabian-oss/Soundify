//! Modulation sources that can be dragged onto knobs, and what knobs show of them.

use egui::{pos2, vec2, Align2, Color32, DragAndDrop, DragValue, LayerId, Order, Pos2, Rect};
use egui::{Response, RichText, Sense, Stroke, StrokeKind, Ui, Vec2};
use soundify_dsp::{ModSource, WarpMode, MAX_ROUTES};
use soundify_model::{
    source_name, Assignment, OscParam, Oscillator, ParamAccess, ParamId, SharedState,
};

use crate::theme;

/// What every control needs to show and change the sound.
#[derive(Clone, Copy)]
pub struct Sound<'a> {
    /// The knobs.
    pub params: &'a dyn ParamAccess,
    /// Everything else.
    pub shared: &'a SharedState,
    /// All assignments, as they are in this picture.
    pub assignments: &'a [Assignment],
}

impl Sound<'_> {
    /// Assignments that move a knob, with their places in the matrix.
    pub fn assigned(&self, id: ParamId) -> impl Iterator<Item = (usize, &Assignment)> {
        let all = self.assignments.iter().enumerate();
        all.filter(move |(_, a)| a.target == id)
    }
}

/// Colour of a source and everything it moves.
pub fn source_color(source: ModSource) -> Color32 {
    match source {
        ModSource::Envelope(_) => theme::ACCENT_ENV,
        ModSource::Lfo(_) => theme::ACCENT_LFO,
        ModSource::Macro(_) => theme::ACCENT_MACRO,
        ModSource::Velocity | ModSource::Note | ModSource::Wheel => theme::ACCENT_MAIN,
    }
}

/// A small label that can be dragged onto a knob, as wide as its text.
pub fn source_chip(ui: &mut Ui, source: ModSource, text: &str, chosen: bool) -> Response {
    let font = theme::small_font();
    let galley = ui.fonts(|f| f.layout_no_wrap(text.to_owned(), font, Color32::WHITE));
    let size = vec2(galley.size().x + 12.0, 20.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    chip_at(ui, rect, source, text, chosen)
}

/// The same at a fixed place.
pub fn chip_at(ui: &Ui, rect: Rect, source: ModSource, text: &str, chosen: bool) -> Response {
    let id = ui.id().with(("source", source));
    let response = ui.interact(rect, id, Sense::click_and_drag());
    response.dnd_set_drag_payload(source);
    let color = source_color(source);
    let active = response.hovered() || response.dragged();
    let fill = match (chosen, active) {
        (true, _) => theme::faded(color, 0.45),
        (_, true) => theme::LINE,
        _ => theme::WELL,
    };
    let painter = ui.painter();
    let stroke = Stroke::new(1.0_f32, theme::faded(color, 0.7));
    painter.rect(rect, 4.0, fill, stroke, StrokeKind::Inside);
    let font = theme::small_font();
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        text,
        font,
        theme::TEXT,
    );
    if response.dragged() {
        show_dragged(ui, source);
    }
    let name = source_name(source);
    response
        .on_hover_cursor(egui::CursorIcon::Grab)
        .on_hover_text(format!("{name}: drag it onto a knob to move that knob"))
}

/// The name of the source beside the mouse.
fn show_dragged(ui: &Ui, source: ModSource) {
    let Some(mouse) = ui.input(|i| i.pointer.hover_pos()) else {
        return;
    };
    let layer = LayerId::new(Order::Tooltip, egui::Id::new("dragged source"));
    let painter = ui.ctx().layer_painter(layer);
    let rect = Rect::from_min_size(mouse + vec2(12.0, 6.0), vec2(64.0, 20.0));
    painter.rect_filled(rect, 4.0, source_color(source));
    let (font, color) = (theme::small_font(), theme::BACKGROUND);
    let name = source_name(source);
    painter.text(rect.center(), Align2::CENTER_CENTER, name, font, color);
}

/// Lets a knob take a source that is dropped on it, and shows that it would.
pub fn take_dropped(ui: &Ui, response: &Response, sound: &Sound, id: ParamId) {
    let Some(source) = DragAndDrop::payload::<ModSource>(ui.ctx()) else {
        return;
    };
    if id.part().is_none() {
        return;
    }
    let over = response.contains_pointer();
    let color = theme::faded(source_color(*source), if over { 1.0 } else { 0.35 });
    let width = if over { 2.0_f32 } else { 1.0 };
    let stroke = Stroke::new(width, color);
    let rect = response.rect;
    ui.painter()
        .rect_stroke(rect, 6.0, stroke, StrokeKind::Inside);
    let known = sound.assigned(id).any(|(_, a)| a.source == *source);
    if over && !known && sound.assignments.len() >= MAX_ROUTES {
        let text = format!("The matrix is full ({MAX_ROUTES}). Remove an assignment first.");
        let layer = response.layer_id;
        egui::show_tooltip_at_pointer(ui.ctx(), layer, response.id.with("full"), |ui| {
            ui.label(RichText::new(text).color(theme::WARNING));
        });
    }
    if response.dnd_release_payload::<ModSource>().is_some() {
        sound.shared.matrix().assign(*source, id);
    }
}

/// Draws how far a knob is moved: a ring per source and a dot where it stands now. `point`
/// gives the place for a knob position and a distance from the usual ring.
pub fn paint_movement(
    ui: &Ui,
    sound: &Sound,
    id: ParamId,
    position: f32,
    point: impl Fn(f32, f32) -> Pos2,
) {
    /// More rings would reach the neighbours.
    const RINGS: usize = 2;
    let mut any = false;
    let active = sound.assigned(id).filter(|(_, a)| a.enabled);
    for (ring, (_, a)) in active.enumerate() {
        any = true;
        if ring < RINGS {
            const POINTS: usize = 24;
            let (low, high) = a.range(position);
            let at = |i: usize| {
                let p = low + (high - low) * i as f32 / POINTS as f32;
                point(p, 3.5 + 2.5 * ring as f32)
            };
            let line: Vec<Pos2> = (0..=POINTS).map(at).collect();
            let stroke = Stroke::new(2.0_f32, source_color(a.source));
            ui.painter().add(egui::Shape::line(line, stroke));
        }
    }
    if let (true, Some(now)) = (any, sound.shared.modulated_position(id)) {
        ui.painter()
            .circle_filled(point(now, 0.0), 3.0, theme::TEXT);
    }
}

/// Menu of a knob: its assignments, and a list of sources to add.
pub fn assignment_menu(ui: &mut Ui, sound: &Sound, id: ParamId) {
    ui.set_min_width(210.0);
    let matrix = sound.shared.matrix();
    ui.label(RichText::new(&id.spec().name).strong());
    for (place, a) in sound.assigned(id) {
        let mut new = *a;
        ui.horizontal(|ui| {
            let changed = edit_assignment(ui, &mut new);
            if ui.button("✖").on_hover_text("Remove").clicked() {
                matrix.edit(|all| remove(all, place));
            } else if changed {
                matrix.edit(|all| replace(all, place, new));
            }
        });
    }
    if follows_newest_note(sound.params, id) {
        let text = "This knob is shared: all notes follow the newest one";
        ui.label(RichText::new(text).color(theme::TEXT_DIM));
    }
    ui.menu_button("Add source", |ui| {
        for source in ModSource::all() {
            if ui.button(source_name(source)).clicked() {
                matrix.assign(source, id);
                ui.close_menu();
            }
        }
    });
}

/// Whether all notes share this knob. A computed warp makes one wave for all of them.
fn follows_newest_note(params: &dyn ParamAccess, id: ParamId) -> bool {
    let shared_wave = |osc: Oscillator| {
        let warp = ParamId::osc(osc, OscParam::Warp);
        let mode = WarpMode::from_index(warp.spec().curve.value(params.get(warp)) as usize);
        let in_wave = [OscParam::Position, OscParam::WarpAmount].map(|p| ParamId::osc(osc, p));
        in_wave.contains(&id) && !matches!(mode, WarpMode::Off | WarpMode::Fm)
    };
    id == ParamId::MASTER || shared_wave(Oscillator::A) || shared_wave(Oscillator::B)
}

/// Source, depth and direction of an assignment. Returns whether something changed.
pub fn edit_assignment(ui: &mut Ui, a: &mut Assignment) -> bool {
    let before = *a;
    ui.checkbox(&mut a.enabled, "").on_hover_text("On or off");
    let name = RichText::new(source_name(a.source)).color(source_color(a.source));
    ui.add_sized(vec2(62.0, 18.0), egui::Label::new(name));
    depth(ui, &mut a.depth);
    let text = if a.bipolar { "↔" } else { "➡" };
    let both = ui.selectable_label(a.bipolar, text);
    let hint = "Move the knob to both sides of its position, or only to one";
    if both.on_hover_text(hint).clicked() {
        a.bipolar = !a.bipolar;
    }
    let inverted = ui.button("±").on_hover_text("Turn the direction around");
    if inverted.clicked() {
        a.depth = -a.depth;
    }
    *a != before
}

fn depth(ui: &mut Ui, depth: &mut f32) {
    let mut percent = *depth * 100.0;
    let field = DragValue::new(&mut percent)
        .range(-100.0..=100.0)
        .speed(0.5)
        .fixed_decimals(0)
        .suffix(" %");
    let size: Vec2 = vec2(58.0, 18.0);
    let response = ui.add_sized(size, field);
    if response
        .on_hover_text("How far it moves the knob. Drag sideways, or click to type")
        .changed()
    {
        *depth = percent / 100.0;
    }
}

/// Changes an assignment. The DAW may have replaced the list meanwhile.
pub fn replace(all: &mut [Assignment], place: usize, new: Assignment) {
    if let Some(a) = all.get_mut(place) {
        *a = new;
    }
}

/// Removes an assignment.
pub fn remove(all: &mut Vec<Assignment>, place: usize) {
    if place < all.len() {
        all.remove(place);
    }
}

/// Part of a knob's place where a chip covers its name.
pub fn label_rect(knob: Rect) -> Rect {
    let top = pos2(knob.left() + 2.0, knob.top() + 42.0);
    Rect::from_min_size(top, vec2(knob.width() - 4.0, 17.0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use soundify_model::ParamStore;

    #[test]
    fn a_computed_warp_makes_its_knobs_shared() {
        let params = ParamStore::default();
        let [position, warp] =
            [OscParam::Position, OscParam::Warp].map(|p| ParamId::osc(Oscillator::A, p));
        let other = ParamId::osc(Oscillator::B, OscParam::Position);
        assert!(!follows_newest_note(&params, position));
        params.change(warp, warp.spec().curve.position(1.0));
        assert!(follows_newest_note(&params, position));
        assert!(!follows_newest_note(&params, other));
        assert!(follows_newest_note(&params, ParamId::MASTER));
    }
}
