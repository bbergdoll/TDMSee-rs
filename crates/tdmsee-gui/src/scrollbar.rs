//! A vertical scrollbar for a scrolled list. GPUI has no built-in one: this reads
//! the list's [`ScrollHandle`] (visible height, maximum offset, current offset)
//! each frame, draws a thumb sized to the visible share of the content, and scrolls
//! the list when the thumb is dragged or the track is clicked.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    canvas, div, fill, point, prelude::*, px, size, Bounds, DispatchPhase, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, ScrollHandle,
};

use crate::theme::{with_alpha, Theme};

const WIDTH: f32 = 10.;
/// The thumb never gets shorter than this, so it stays easy to grab.
const MIN_THUMB: f32 = 24.;

/// Where the thumb sits on the track, in window pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Geometry {
    pub track_top: f32,
    pub track_height: f32,
    pub thumb_top: f32,
    pub thumb_height: f32,
    /// How far the content can scroll.
    pub max_scroll: f32,
}

impl Geometry {
    /// `viewport` is the visible height, `max_scroll` how far the content can
    /// scroll, `scrolled` how far it has (GPUI offsets are negative as you scroll
    /// down; pass the positive distance). `None` when everything fits.
    pub fn new(
        viewport: f32,
        max_scroll: f32,
        scrolled: f32,
        track_top: f32,
        track_height: f32,
    ) -> Option<Self> {
        if max_scroll <= 0.5 || viewport <= 0. || track_height <= 0. {
            return None;
        }
        let thumb_height = (track_height * viewport / (viewport + max_scroll))
            .max(MIN_THUMB)
            .min(track_height);
        let travel = track_height - thumb_height;
        let fraction = (scrolled / max_scroll).clamp(0., 1.);
        Some(Self {
            track_top,
            track_height,
            thumb_top: track_top + travel * fraction,
            thumb_height,
            max_scroll,
        })
    }

    pub fn thumb_contains(&self, y: f32) -> bool {
        y >= self.thumb_top && y <= self.thumb_top + self.thumb_height
    }

    /// The scroll distance that puts the thumb's top at `thumb_top`.
    pub fn scroll_for_thumb_top(&self, thumb_top: f32) -> f32 {
        let travel = self.track_height - self.thumb_height;
        if travel <= 0. {
            return 0.;
        }
        ((thumb_top - self.track_top) / travel).clamp(0., 1.) * self.max_scroll
    }
}

/// An overlay scrollbar for the list tracked by `handle`. Place it as the last
/// child of a `relative` container holding the list. `drag` remembers where the
/// thumb was grabbed while a drag is in progress, across frames.
pub fn vertical_scrollbar(
    id: &'static str,
    handle: ScrollHandle,
    drag: Rc<Cell<Option<f32>>>,
    theme: &Theme,
) -> impl IntoElement {
    // The handle holds what the list measured last frame. Only take mouse input
    // away from the rows underneath when there is something to scroll.
    let scrollable = handle.max_offset().height > px(0.5);
    let dragging = drag.get().is_some();
    let thumb_color = with_alpha(theme.muted, if dragging { 0.8 } else { 0.5 });

    div()
        .id(id)
        .absolute()
        .top_0()
        .right_0()
        .bottom_0()
        .w(px(WIDTH))
        .when(scrollable, |el| el.occlude())
        .child(
            canvas(
                |_, _, _| {},
                move |bounds, _, window, _| {
                    let Some(geometry) = geometry(&handle, bounds) else {
                        return;
                    };
                    let thumb = Bounds::new(
                        point(bounds.left() + px(2.), px(geometry.thumb_top)),
                        size(bounds.size.width - px(4.), px(geometry.thumb_height)),
                    );
                    window.paint_quad(fill(thumb, thumb_color).corner_radii(px(3.)));

                    let (down_handle, down_drag) = (handle.clone(), drag.clone());
                    window.on_mouse_event(move |e: &MouseDownEvent, phase, window, cx| {
                        if phase != DispatchPhase::Bubble
                            || e.button != MouseButton::Left
                            || !bounds.contains(&e.position)
                        {
                            return;
                        }
                        let y = f32::from(e.position.y);
                        let grab = if geometry.thumb_contains(y) {
                            y - geometry.thumb_top
                        } else {
                            // Clicking the track centres the thumb there.
                            let grab = geometry.thumb_height / 2.;
                            scroll_to(&down_handle, geometry.scroll_for_thumb_top(y - grab));
                            grab
                        };
                        down_drag.set(Some(grab));
                        cx.stop_propagation();
                        window.refresh();
                    });

                    let (move_handle, move_drag) = (handle.clone(), drag.clone());
                    window.on_mouse_event(move |e: &MouseMoveEvent, phase, window, cx| {
                        let Some(grab) = move_drag.get() else { return };
                        if phase != DispatchPhase::Bubble {
                            return;
                        }
                        if e.pressed_button != Some(MouseButton::Left) {
                            move_drag.set(None);
                            return;
                        }
                        let top = f32::from(e.position.y) - grab;
                        scroll_to(&move_handle, geometry.scroll_for_thumb_top(top));
                        cx.stop_propagation();
                        window.refresh();
                    });

                    let up_drag = drag.clone();
                    window.on_mouse_event(move |_: &MouseUpEvent, phase, window, _| {
                        if phase == DispatchPhase::Bubble && up_drag.take().is_some() {
                            window.refresh();
                        }
                    });
                },
            )
            .size_full(),
        )
}

fn geometry(handle: &ScrollHandle, track: Bounds<gpui::Pixels>) -> Option<Geometry> {
    Geometry::new(
        f32::from(handle.bounds().size.height),
        f32::from(handle.max_offset().height),
        -f32::from(handle.offset().y),
        f32::from(track.top()),
        f32::from(track.size.height),
    )
}

fn scroll_to(handle: &ScrollHandle, distance: f32) {
    let offset = handle.offset();
    handle.set_offset(point(offset.x, px(-distance)));
}

#[cfg(test)]
mod tests {
    use super::Geometry;

    #[test]
    fn no_bar_when_everything_fits() {
        assert_eq!(Geometry::new(400., 0., 0., 0., 400.), None);
    }

    #[test]
    fn thumb_is_sized_and_placed_by_the_visible_share() {
        // 400 px visible of 1600 px: a quarter-height thumb.
        let g = Geometry::new(400., 1200., 0., 100., 400.).unwrap();
        assert_eq!((g.thumb_top, g.thumb_height), (100., 100.));
        let g = Geometry::new(400., 1200., 600., 100., 400.).unwrap();
        assert_eq!(g.thumb_top, 250., "halfway down the 300 px of travel");
        let g = Geometry::new(400., 1200., 1200., 100., 400.).unwrap();
        assert_eq!(g.thumb_top, 400., "at the bottom");
    }

    #[test]
    fn long_lists_keep_a_grabbable_thumb() {
        let g = Geometry::new(400., 1_000_000., 0., 0., 400.).unwrap();
        assert_eq!(g.thumb_height, 24.);
    }

    #[test]
    fn dragging_maps_back_to_scroll_distance() {
        let g = Geometry::new(400., 1200., 0., 100., 400.).unwrap();
        assert_eq!(g.scroll_for_thumb_top(250.), 600.);
        assert_eq!(g.scroll_for_thumb_top(-50.), 0., "clamped at the top");
        assert_eq!(
            g.scroll_for_thumb_top(9_999.),
            1200.,
            "clamped at the bottom"
        );
        assert!(g.thumb_contains(150.) && !g.thumb_contains(250.));
    }
}
