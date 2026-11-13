//! A title bar and resize edges for when the app draws the window's frame itself.
//! Wayland desktops such as GNOME draw no frame for apps, and GPUI cannot tell
//! that apart from one that does, so on Linux the window asks for client-side
//! decorations (see main.rs) and these pieces stand in whenever GPUI reports
//! [`Decorations::Client`]. On macOS and Windows, and on X11 without a
//! compositor, the platform draws the frame and none of this is shown.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    canvas, div, prelude::*, px, CursorStyle, Decorations, DispatchPhase, HitboxBehavior,
    MouseButton, MouseDownEvent, MouseMoveEvent, Pixels, Point, ResizeEdge, Size, Tiling, Window,
};

use crate::icons::{icon, Icon};
use crate::theme::Theme;

/// Height of the title bar.
const TITLE_BAR_HEIGHT: f32 = 34.;
/// How far in from the window's edge a press starts a resize.
const RESIZE_BORDER: f32 = 6.;

/// The tiling state when the app has to draw its own frame, or `None` when the
/// platform draws it.
pub fn client_decorations(window: &Window) -> Option<Tiling> {
    match window.window_decorations() {
        Decorations::Client { tiling } => Some(tiling),
        Decorations::Server => None,
    }
}

/// A title bar showing `title`, with minimize, maximize and close buttons.
/// Dragging it moves the window, double-clicking maximizes or restores it, and a
/// right click opens the desktop's window menu. `drag` remembers a press until the
/// pointer moves, so a double click is not swallowed by the move.
pub fn title_bar(
    title: &str,
    drag: Rc<Cell<bool>>,
    window: &Window,
    theme: &Theme,
) -> impl IntoElement {
    let controls = window.window_controls();
    let maximized = window.is_maximized();
    let (down_drag, move_drag, up_drag) = (drag.clone(), drag.clone(), drag);

    div()
        .id("title-bar")
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .justify_end()
        .gap(px(2.))
        .h(px(TITLE_BAR_HEIGHT))
        .px(px(6.))
        .bg(theme.toolbar)
        .on_mouse_down(MouseButton::Left, move |e, window, _| {
            if e.click_count >= 2 {
                down_drag.set(false);
                window.zoom_window();
            } else {
                down_drag.set(true);
            }
        })
        .on_mouse_up(MouseButton::Left, move |_, _, _| up_drag.set(false))
        // Any motion after a press starts the move, even when a quick flick has
        // already carried the pointer off the bar.
        .child(
            canvas(
                |_, _, _| {},
                move |_, _, window, _| {
                    let move_drag = move_drag.clone();
                    window.on_mouse_event(move |e: &MouseMoveEvent, phase, window, _| {
                        if phase != DispatchPhase::Bubble || !move_drag.get() {
                            return;
                        }
                        move_drag.set(false);
                        if e.pressed_button == Some(MouseButton::Left) {
                            window.start_window_move();
                        }
                    });
                },
            )
            .absolute()
            .size_0(),
        )
        .on_mouse_down(MouseButton::Right, |e, window, _| {
            window.show_window_menu(e.position)
        })
        // The title, centred on the whole bar rather than the space left of the
        // buttons.
        .child(
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(13.))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .child(title.to_owned()),
        )
        .when(controls.minimize, |el| {
            el.child(
                control("window-minimize", Icon::WindowMinimize, theme)
                    .on_click(|_, window, _| window.minimize_window()),
            )
        })
        .when(controls.maximize, |el| {
            el.child(
                control(
                    "window-maximize",
                    if maximized {
                        Icon::WindowRestore
                    } else {
                        Icon::WindowMaximize
                    },
                    theme,
                )
                .on_click(|_, window, _| window.zoom_window()),
            )
        })
        .child(
            control("window-close", Icon::Close, theme)
                .on_click(|_, window, _| window.remove_window()),
        )
}

/// A title bar button. It keeps presses to itself so they never start a drag.
fn control(id: &'static str, kind: Icon, theme: &Theme) -> gpui::Stateful<gpui::Div> {
    let hover = theme.hover;
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(26.))
        .rounded_full()
        .hover(move |s| s.bg(hover))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(icon(kind, theme.text, 14.))
}

/// An invisible layer over the whole window that shows resize cursors along the
/// window's edges and starts a resize when one is pressed. Place it last, so it
/// sits above the content. Edges that are tiled against the screen do not resize.
pub fn resize_edges(tiling: Tiling) -> impl IntoElement {
    canvas(
        |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
        move |bounds, hitbox, window, _| {
            let size = bounds.size;
            if let Some(edge) = resize_edge(window.mouse_position(), size, tiling) {
                window.set_cursor_style(cursor_for(edge), &hitbox);
            }
            window.on_mouse_event(move |e: &MouseDownEvent, phase, window, cx| {
                if phase != DispatchPhase::Capture || e.button != MouseButton::Left {
                    return;
                }
                if let Some(edge) = resize_edge(e.position, size, tiling) {
                    cx.stop_propagation();
                    window.start_window_resize(edge);
                }
            });
        },
    )
    .absolute()
    .size_full()
}

fn cursor_for(edge: ResizeEdge) -> CursorStyle {
    match edge {
        ResizeEdge::Top | ResizeEdge::Bottom => CursorStyle::ResizeUpDown,
        ResizeEdge::Left | ResizeEdge::Right => CursorStyle::ResizeLeftRight,
        ResizeEdge::TopLeft | ResizeEdge::BottomRight => CursorStyle::ResizeUpLeftDownRight,
        ResizeEdge::TopRight | ResizeEdge::BottomLeft => CursorStyle::ResizeUpRightDownLeft,
    }
}

/// Which edge or corner of a window of `size` the point `at` is on, if any.
fn resize_edge(at: Point<Pixels>, size: Size<Pixels>, tiling: Tiling) -> Option<ResizeEdge> {
    let border = px(RESIZE_BORDER);
    let top = !tiling.top && at.y < border;
    let bottom = !tiling.bottom && at.y > size.height - border;
    let left = !tiling.left && at.x < border;
    let right = !tiling.right && at.x > size.width - border;
    Some(match (top, bottom, left, right) {
        (true, _, true, _) => ResizeEdge::TopLeft,
        (true, _, _, true) => ResizeEdge::TopRight,
        (_, true, true, _) => ResizeEdge::BottomLeft,
        (_, true, _, true) => ResizeEdge::BottomRight,
        (true, ..) => ResizeEdge::Top,
        (_, true, ..) => ResizeEdge::Bottom,
        (_, _, true, _) => ResizeEdge::Left,
        (.., true) => ResizeEdge::Right,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{point, size};

    fn edge(x: f32, y: f32, tiling: Tiling) -> Option<ResizeEdge> {
        resize_edge(point(px(x), px(y)), size(px(800.), px(600.)), tiling)
    }

    #[test]
    fn edges_and_corners() {
        let free = Tiling::default();
        assert_eq!(edge(400., 300., free), None);
        assert_eq!(edge(2., 300., free), Some(ResizeEdge::Left));
        assert_eq!(edge(798., 300., free), Some(ResizeEdge::Right));
        assert_eq!(edge(400., 2., free), Some(ResizeEdge::Top));
        assert_eq!(edge(400., 598., free), Some(ResizeEdge::Bottom));
        assert_eq!(edge(2., 2., free), Some(ResizeEdge::TopLeft));
        assert_eq!(edge(798., 598., free), Some(ResizeEdge::BottomRight));
    }

    #[test]
    fn tiled_edges_do_not_resize() {
        let tiled_left = Tiling {
            left: true,
            ..Tiling::default()
        };
        assert_eq!(edge(2., 300., tiled_left), None);
        assert_eq!(edge(2., 2., tiled_left), Some(ResizeEdge::Top));
        assert_eq!(edge(400., 300., Tiling::tiled()), None);
        assert_eq!(edge(2., 2., Tiling::tiled()), None);
    }
}
