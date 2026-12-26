//! The window's own frame: minimize, full size and close buttons, moving the window at its
//! top row and changing its size at its edges. The system draws none of this for a window
//! without decorations.
//!
//! The buttons are drawn from three plain shapes (a bar, a frame, a square), each with a
//! gradient of two colours from the upper left to the lower right, soft at rest and full under
//! the mouse. All apps of the owner have them; they come from Musiton.

use eframe::egui::{
    self, pos2, vec2, Align2, Color32, CursorIcon, Mesh, Painter, PointerButton, Pos2, Rect,
    ResizeDirection, Response, Sense, Ui, ViewportCommand,
};

/// Width of a button.
const BUTTON: f32 = 42.0;
/// Size of its picture (a multiple of 4, so that its parts lie on whole points).
const ICON: f32 = 16.0;
/// How close to the window's edge the mouse changes its size.
const EDGE: f32 = 5.0;
/// The same along an edge from a corner.
const CORNER: f32 = 14.0;

/// What a button does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Button {
    Minimize,
    /// Full size, or back.
    Maximize,
    Close,
}

impl Button {
    /// The gradient's two colours, upper left and lower right: soft at rest, full under the
    /// mouse.
    fn colors(self, hovered: bool) -> (Color32, Color32) {
        let rgb = Color32::from_rgb;
        let (full, soft) = match self {
            Self::Minimize => (
                (rgb(255, 228, 92), rgb(255, 61, 139)),
                (rgb(255, 243, 168), rgb(255, 122, 176)),
            ),
            Self::Maximize => (
                (rgb(47, 243, 224), rgb(122, 44, 255)),
                (rgb(157, 255, 245), rgb(168, 120, 255)),
            ),
            Self::Close => (
                (rgb(255, 176, 46), rgb(224, 0, 45)),
                (rgb(255, 212, 138), rgb(255, 74, 102)),
            ),
        };
        if hovered {
            full
        } else {
            soft
        }
    }

    /// Its picture inside `r`: rectangles without overlaps.
    fn shape(self, r: Rect) -> Vec<Rect> {
        let q = r.width() / 4.0;
        let part = |x0: f32, y0: f32, x1: f32, y1: f32| {
            Rect::from_min_max(r.min + vec2(x0, y0) * q, r.min + vec2(x1, y1) * q)
        };
        match self {
            Self::Minimize => vec![part(0.0, 3.0, 4.0, 4.0)],
            Self::Maximize => vec![
                part(0.0, 0.0, 4.0, 1.0),
                part(0.0, 1.0, 1.0, 3.0),
                part(3.0, 1.0, 4.0, 3.0),
                part(0.0, 3.0, 4.0, 4.0),
            ],
            Self::Close => vec![r],
        }
    }
}

/// Fills `parts` of `whole` with one gradient that runs over all of `whole`.
fn gradient(painter: &Painter, whole: Rect, parts: &[Rect], (from, to): (Color32, Color32)) {
    let color = |p: Pos2| {
        let along = (p - whole.min) / whole.size();
        from.lerp_to_gamma(to, ((along.x + along.y) / 2.0).clamp(0.0, 1.0))
    };
    let mut mesh = Mesh::default();
    for r in parts {
        let first = mesh.vertices.len() as u32;
        for p in [
            r.left_top(),
            r.right_top(),
            r.right_bottom(),
            r.left_bottom(),
        ] {
            mesh.colored_vertex(p, color(p));
        }
        mesh.add_triangle(first, first + 1, first + 2);
        mesh.add_triangle(first, first + 2, first + 3);
    }
    painter.add(egui::Shape::mesh(mesh));
}

fn button(ui: &mut Ui, rect: Rect, kind: Button, name: &str) -> Response {
    let resp = ui.interact(rect, ui.id().with(("window", name)), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), name));
    let hovered = resp.hovered() || resp.has_focus();
    if hovered {
        let shade = ui.visuals().widgets.inactive.weak_bg_fill;
        ui.painter().rect_filled(rect, 0.0, shade);
    }
    let corner = (rect.center() - vec2(ICON, ICON) / 2.0).round();
    let icon = Rect::from_min_size(corner, vec2(ICON, ICON));
    let colors = kind.colors(hovered);
    let parts = kind.shape(icon);
    let whole = parts.iter().copied().reduce(|a, b| a.union(b));
    gradient(ui.painter(), whole.unwrap_or(icon), &parts, colors);
    resp.on_hover_text(name)
}

fn is_maximized(ui: &Ui) -> bool {
    ui.input(|i| i.viewport().maximized.unwrap_or(false))
}

/// Lets the system move or resize the window with the pressed mouse. It keeps the release of
/// the button for itself, so egui would think it still down and ignore the next press.
fn hand_over(ctx: &egui::Context, command: ViewportCommand) {
    ctx.send_viewport_cmd(command);
    ctx.stop_dragging();
    ctx.input_mut(|i| i.pointer = egui::PointerState::default());
}

/// The rest of a window's top row: `title` in the middle, the buttons at the right end.
/// Dragging the row moves the window, a double-click makes it full size and back.
pub fn rest_of_row(ui: &mut Ui, title: &str) {
    let maximized = is_maximized(ui);
    let size = vec2(
        ui.available_width().max(3.0 * BUTTON),
        ui.max_rect().height(),
    );
    let (row, _) = ui.allocate_exact_size(size, Sense::hover());
    let split = row.right() - 3.0 * BUTTON;
    // Not under the buttons: who presses one and slides off it does not want to move the window.
    let handle = Rect::from_min_max(row.min, pos2(split, row.bottom()));
    let drag = ui.interact(
        handle,
        ui.id().with("window handle"),
        Sense::click_and_drag(),
    );
    let ctx = ui.ctx().clone();
    if drag.double_clicked_by(PointerButton::Primary) {
        ctx.send_viewport_cmd(ViewportCommand::Maximized(!maximized));
    } else if drag.drag_started_by(PointerButton::Primary) {
        hand_over(&ctx, ViewportCommand::StartDrag);
    }
    let words = Rect::from_min_max(row.min, pos2(split - 8.0, row.bottom()));
    let color = ui.visuals().weak_text_color();
    let font = egui::TextStyle::Body.resolve(ui.style());
    let text = ui.painter().layout_no_wrap(title.to_owned(), font, color);
    // In the middle of the window if there is room, else in the middle of what is left.
    let half = text.size().x / 2.0;
    let middle = ui.ctx().screen_rect().center().x;
    let x = if middle - half > words.left() + 8.0 && middle + half < words.right() {
        middle
    } else {
        words.center().x.max(words.left() + 8.0 + half)
    };
    let at = Align2::CENTER_CENTER
        .anchor_size(pos2(x, row.center().y), text.size())
        .min;
    ui.painter().with_clip_rect(words).galley(at, text, color);

    let full = if maximized { "Restore" } else { "Maximize" };
    let buttons = [
        (
            Button::Minimize,
            "Minimize",
            ViewportCommand::Minimized(true),
        ),
        (
            Button::Maximize,
            full,
            ViewportCommand::Maximized(!maximized),
        ),
        (Button::Close, "Close", ViewportCommand::Close),
    ];
    for (i, (kind, name, command)) in buttons.into_iter().enumerate() {
        let left = split + i as f32 * BUTTON;
        let rect = Rect::from_min_size(pos2(left, row.top()), vec2(BUTTON, row.height()));
        if button(ui, rect, kind, name).clicked() {
            ctx.send_viewport_cmd(command);
        }
    }
}

/// Which way the mouse at `p` would change the size of a window `r`: near an edge, or along it
/// near a corner.
fn direction(r: Rect, p: Pos2) -> Option<(ResizeDirection, CursorIcon)> {
    use ResizeDirection as D;
    if !r.contains(p) || r.shrink(EDGE).contains(p) {
        return None;
    }
    // -1 at the left or top end, 1 at the other one.
    let end = |p: f32, min: f32, max: f32, reach: f32| {
        i8::from(p > max - reach) - i8::from(p < min + reach)
    };
    let (x, y) = (
        end(p.x, r.left(), r.right(), EDGE),
        end(p.y, r.top(), r.bottom(), EDGE),
    );
    let x = if y == 0 {
        x
    } else {
        end(p.x, r.left(), r.right(), CORNER)
    };
    let y = if x == 0 {
        y
    } else {
        end(p.y, r.top(), r.bottom(), CORNER)
    };
    Some(match (x, y) {
        (-1, -1) => (D::NorthWest, CursorIcon::ResizeNorthWest),
        (1, -1) => (D::NorthEast, CursorIcon::ResizeNorthEast),
        (-1, 1) => (D::SouthWest, CursorIcon::ResizeSouthWest),
        (1, 1) => (D::SouthEast, CursorIcon::ResizeSouthEast),
        (-1, _) => (D::West, CursorIcon::ResizeWest),
        (1, _) => (D::East, CursorIcon::ResizeEast),
        (_, -1) => (D::North, CursorIcon::ResizeNorth),
        _ => (D::South, CursorIcon::ResizeSouth),
    })
}

/// Lets the mouse change the window's size at its edges and draws a thin line around it.
/// Call it after everything else: the edges lie on top.
pub fn frame(ui: &mut Ui) {
    if is_maximized(ui) || ui.input(|i| i.viewport().fullscreen.unwrap_or(false)) {
        return;
    }
    let window = ui.ctx().screen_rect();
    // Also over the other panels.
    ui.set_clip_rect(window);
    let mouse = ui.input(|i| i.pointer.latest_pos());
    let place = mouse.and_then(|p| Some((p, direction(window, p)?)));
    if let Some((mouse, (direction, cursor))) = place {
        // Only where the mouse is, so that nothing below it competes.
        let zone = Rect::from_center_size(mouse, vec2(2.0, 2.0));
        let id = ui.id().with("window edge");
        let resp = ui.interact(zone, id, Sense::click_and_drag());
        if resp.on_hover_cursor(cursor).is_pointer_button_down_on()
            && ui.input(|i| i.pointer.button_pressed(PointerButton::Primary))
        {
            hand_over(ui.ctx(), ViewportCommand::BeginResize(direction));
        }
    }
    let line = ui.visuals().window_stroke;
    ui.painter()
        .rect_stroke(window, 0.0, line, egui::StrokeKind::Inside);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_stay_inside_and_do_not_overlap() {
        let r = Rect::from_min_size(pos2(10.0, 20.0), vec2(ICON, ICON));
        for (kind, share) in [
            (Button::Minimize, 0.25),
            (Button::Maximize, 0.75),
            (Button::Close, 1.0),
        ] {
            let parts = kind.shape(r);
            assert!(parts.iter().all(|p| r.contains_rect(*p)));
            let area: f32 = parts.iter().map(|p| p.area()).sum();
            assert_eq!(area, share * r.area(), "{kind:?}");
        }
    }

    #[test]
    fn edges_and_corners_change_the_size_their_way() {
        use ResizeDirection as D;
        let r = Rect::from_min_size(pos2(0.0, 0.0), vec2(200.0, 100.0));
        for (x, y, wanted) in [
            (2.0, 50.0, Some(D::West)),
            (198.0, 50.0, Some(D::East)),
            (100.0, 2.0, Some(D::North)),
            (100.0, 98.0, Some(D::South)),
            (198.0, 98.0, Some(D::SouthEast)),
            (190.0, 98.0, Some(D::SouthEast)),
            (198.0, 90.0, Some(D::SouthEast)),
            (2.0, 10.0, Some(D::NorthWest)),
            (10.0, 98.0, Some(D::SouthWest)),
            (190.0, 1.0, Some(D::NorthEast)),
            (190.0, 90.0, None),
            (100.0, 50.0, None),
            (300.0, 50.0, None),
        ] {
            let found = direction(r, pos2(x, y)).map(|(d, _)| d);
            assert_eq!(found, wanted, "{x} {y}");
        }
    }
}
