//! Modulation sources that can be dragged onto knobs, and what knobs show of them.

use egui::{vec2, Align2, Color32, Context, DragAndDrop, DragValue, LayerId, Order, Pos2, Rect};
use egui::{Response, RichText, Sense, Stroke, StrokeKind, Ui, Vec2};
use soundify_dsp::{ModSource, MAX_ROUTES};
use soundify_model::{
    shared_warps, source_name, Assignment, OscParam, Oscillator, ParamAccess, ParamId, SharedState,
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

    /// What a source moves, also where it only decides how much of another one arrives.
    pub fn moved_by(&self, source: ModSource) -> impl Iterator<Item = ParamId> + '_ {
        let all = self.assignments.iter();
        all.filter(move |a| a.enabled && (a.source == source || a.via == Some(source)))
            .map(|a| a.target)
    }
}

/// Colour of a source and everything it moves.
pub fn source_color(source: ModSource) -> Color32 {
    match source {
        ModSource::Envelope(_) => theme::ACCENT_ENV,
        ModSource::Lfo(_) => theme::ACCENT_LFO,
        ModSource::Macro(_) => theme::ACCENT_MACRO,
        ModSource::Velocity
        | ModSource::Note
        | ModSource::Wheel
        | ModSource::Pressure
        | ModSource::Random => theme::ACCENT_MAIN,
    }
}

/// Where the source under the mouse is kept, with the number of the picture.
fn pointed_place() -> egui::Id {
    egui::Id::new("source under the mouse")
}

/// The source that the mouse points at. Knobs can be drawn before the sources, so the
/// picture before counts too.
pub fn pointed_source(ctx: &Context) -> Option<ModSource> {
    let (source, picture) = ctx.data(|d| d.get_temp::<(ModSource, u64)>(pointed_place()))?;
    (picture + 1 >= ctx.cumulative_pass_nr()).then_some(source)
}

/// Lights a control up while the mouse points at a source that moves it.
pub fn light_up(ui: &Ui, rect: Rect, sound: &Sound, id: ParamId) {
    light_up_for(ui, rect, sound, |target| target == id);
}

/// The same for a button that leads to some controls: `leads_to` tells which.
pub fn light_up_for(ui: &Ui, rect: Rect, sound: &Sound, leads_to: impl Fn(ParamId) -> bool) {
    let Some(source) = pointed_source(ui.ctx()) else {
        return;
    };
    if !sound.moved_by(source).any(leads_to) {
        return;
    }
    let color = source_color(source);
    let (fill, line) = (theme::faded(color, 0.18), Stroke::new(1.5_f32, color));
    ui.painter().rect(rect, 6.0, fill, line, StrokeKind::Inside);
}

/// A small label that can be dragged onto a knob, as wide as its text.
pub fn source_chip(
    ui: &mut Ui,
    sound: &Sound,
    source: ModSource,
    text: &str,
    chosen: bool,
) -> Response {
    let font = theme::small_font();
    let galley = ui.fonts(|f| f.layout_no_wrap(text.to_owned(), font, Color32::WHITE));
    let size = vec2(galley.size().x + 12.0, 20.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    chip_at(ui, rect, sound, source, text, chosen)
}

/// The same at a fixed place.
pub fn chip_at(
    ui: &Ui,
    rect: Rect,
    sound: &Sound,
    source: ModSource,
    text: &str,
    chosen: bool,
) -> Response {
    let id = ui.id().with(("source", source));
    let response = ui.interact(rect, id, Sense::click_and_drag());
    response.dnd_set_drag_payload(source);
    let color = source_color(source);
    let active = response.hovered() || response.dragged();
    if response.hovered() && !response.dragged() {
        let now = (source, ui.ctx().cumulative_pass_nr());
        ui.data_mut(|d| d.insert_temp(pointed_place(), now));
    }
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
        .on_hover_ui(|ui| {
            let moved = moved_names(sound, source);
            ui.label(format!(
                "{name}: drag it onto a knob to move that knob{moved}"
            ));
        })
}

/// What a source moves, as further lines for its hint: some of it may be on another page.
fn moved_names(sound: &Sound, source: ModSource) -> String {
    /// More would cover the knobs.
    const SHOWN: usize = 6;
    let mut names: Vec<&str> = Vec::new();
    for id in sound.moved_by(source) {
        let name = id.spec().name.as_str();
        if !names.contains(&name) {
            names.push(name);
        }
    }
    let mut text = String::new();
    for name in names.iter().take(SHOWN) {
        text += "\n• ";
        text += name;
    }
    if names.len() > SHOWN {
        text += &format!("\n… and {} more", names.len() - SHOWN);
    }
    text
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
    let mut mover: Option<ModSource> = None;
    let active = sound.assigned(id).filter(|(_, a)| a.enabled);
    for (ring, (_, a)) in active.enumerate() {
        // One that moves by itself gives the colour; the others mostly stand still.
        let moves = |s: ModSource| matches!(s, ModSource::Envelope(_) | ModSource::Lfo(_));
        if mover.is_none_or(|first| !moves(first) && moves(a.source)) {
            mover = Some(a.source);
        }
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
    if let (Some(source), Some(now)) = (mover, sound.shared.modulated_position(id)) {
        let color = source_color(source);
        // The way from where the knob stands to where it sounds, in the colour of what moves it.
        const POINTS: usize = 24;
        let at = |i: usize| point(position + (now - position) * i as f32 / POINTS as f32, 0.0);
        let way: Vec<Pos2> = (0..=POINTS).map(at).collect();
        let painter = ui.painter();
        if (now - position).abs() > 1.0e-3 {
            painter.add(egui::Shape::line(way, Stroke::new(4.0_f32, color)));
        }
        let place = point(now, 0.0);
        painter.circle_filled(place, 7.0, theme::faded(color, 0.35));
        painter.circle(place, 4.0, theme::TEXT, Stroke::new(1.5_f32, color));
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
        let in_wave = [
            OscParam::Position,
            OscParam::WarpAmount,
            OscParam::Warp2Amount,
        ];
        in_wave.iter().any(|p| ParamId::osc(osc, *p) == id) && shared_warps(osc, params)
    };
    id == ParamId::MASTER || Oscillator::ALL.into_iter().any(shared_wave)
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

/// Curve and second source of an assignment.
pub fn edit_details(ui: &mut Ui, a: &mut Assignment) {
    percent(
        ui,
        &mut a.curve,
        "Curve",
        "Bends the way of the source: above 0 it starts slowly, below 0 fast. Drag sideways, or click to type",
    );
    let name = a
        .via
        .map_or("via …".to_owned(), |v| format!("via {}", source_name(v)));
    let color = a.via.map_or(theme::TEXT_DIM, source_color);
    let menu = egui::ComboBox::from_id_salt("via")
        .width(112.0)
        .selected_text(RichText::new(name).color(color))
        .show_ui(ui, |ui| {
            ui.selectable_value(&mut a.via, None, "Nothing");
            for source in ModSource::all() {
                ui.selectable_value(&mut a.via, Some(source), source_name(source));
            }
        });
    let hint = "A second source that decides how much of this one arrives. For example: the mod \
        wheel brings an LFO in";
    menu.response.on_hover_text(hint);
}

fn percent(ui: &mut Ui, value: &mut f32, name: &str, hint: &str) {
    let mut percent = *value * 100.0;
    let field = DragValue::new(&mut percent)
        .range(-100.0..=100.0)
        .speed(0.5)
        .fixed_decimals(0)
        .prefix(format!("{name} "));
    let response = ui.add_sized(vec2(76.0, 18.0), field);
    if response.on_hover_text(hint).changed() {
        *value = percent / 100.0;
    }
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

    const LFO: ModSource = ModSource::Lfo(0);

    #[test]
    fn a_source_moves_what_it_is_assigned_to_or_lets_through() {
        let (params, shared) = (ParamStore::default(), SharedState::default());
        let mut through = Assignment::new(ModSource::Wheel, ParamId::FILTER_RESONANCE);
        through.via = Some(LFO);
        let mut off = Assignment::new(LFO, ParamId::MASTER);
        off.enabled = false;
        let assignments = [
            Assignment::new(LFO, ParamId::FILTER_CUTOFF),
            through,
            off,
            Assignment::new(ModSource::Note, ParamId::SUB_LEVEL),
        ];
        let sound = Sound {
            params: &params,
            shared: &shared,
            assignments: &assignments,
        };
        let moved: Vec<_> = sound.moved_by(LFO).collect();
        assert_eq!(moved, [ParamId::FILTER_CUTOFF, ParamId::FILTER_RESONANCE]);
        let names = moved_names(&sound, LFO);
        assert_eq!(names.matches('\n').count(), 2, "{names}");
        assert_eq!(moved_names(&sound, ModSource::Random), "");
    }

    #[test]
    fn a_moved_knob_glows_and_others_do_not() {
        let (params, shared) = (ParamStore::default(), SharedState::default());
        let sound = Sound {
            params: &params,
            shared: &shared,
            assignments: &[Assignment::new(LFO, ParamId::FILTER_CUTOFF)],
        };
        let shapes = |id: ParamId, pointed: bool| {
            let ctx = Context::default();
            let output = ctx.run(egui::RawInput::default(), |ctx| {
                if pointed {
                    let now = (LFO, ctx.cumulative_pass_nr());
                    ctx.data_mut(|d| d.insert_temp(pointed_place(), now));
                }
                egui::CentralPanel::default().show(ctx, |ui| {
                    crate::knob::knob(ui, &sound, id, theme::ACCENT_A);
                    crate::number::number(ui, &sound, id, 80.0, theme::ACCENT_A);
                });
            });
            output.shapes.len()
        };
        let cutoff = ParamId::FILTER_CUTOFF;
        // One frame around the knob, one around the field.
        assert_eq!(shapes(cutoff, true), shapes(cutoff, false) + 2);
        let other = ParamId::FILTER_RESONANCE;
        assert_eq!(shapes(other, true), shapes(other, false));
    }

    #[test]
    fn only_the_source_under_the_mouse_lights_knobs_up() {
        let (params, shared) = (ParamStore::default(), SharedState::default());
        let sound = Sound {
            params: &params,
            shared: &shared,
            assignments: &[],
        };
        let ctx = Context::default();
        let chip = Rect::from_min_size(Pos2::new(50.0, 50.0), vec2(40.0, 20.0));
        let pointed = |mouse: Pos2| {
            let mut seen = None;
            // A control knows that the mouse is over it one picture later.
            for _ in 0..3 {
                let input = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(200.0, 200.0))),
                    events: vec![egui::Event::PointerMoved(mouse)],
                    ..egui::RawInput::default()
                };
                let _ = ctx.run(input, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        seen = pointed_source(ctx);
                        chip_at(ui, chip, &sound, LFO, "LFO 1", false);
                    });
                });
            }
            seen
        };
        assert_eq!(pointed(Pos2::new(5.0, 5.0)), None);
        assert_eq!(pointed(chip.center()), Some(LFO));
        assert_eq!(pointed(Pos2::new(5.0, 5.0)), None);
    }
}
