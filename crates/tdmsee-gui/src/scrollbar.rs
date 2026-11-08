//! Scrollbars for scrolled lists and panes. GPUI has no built-in one: this reads
//! the area's [`ScrollHandle`] (visible size, maximum offset, current offset) each
//! frame, draws a thumb sized to the visible share of the content, and scrolls the
//! area when the thumb is dragged or the track is clicked.
//!
//! A bar is absolutely positioned: put it in a `relative` container next to the
//! scrolled content and place it with `top`/`right`/`bottom`/`left`. Reserve
//! [`GUTTER`] on that side of the content so text never runs under the bar.
//!
//! Bars stay hidden until the pointer is over their area (or a bar is being
//! dragged), like overlay scrollbars on macOS: give the container `.group(..)`
//! with the same name passed here.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    canvas, div, fill, point, prelude::*, px, size, Bounds, DispatchPhase, Div, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, ScrollHandle, Stateful,
};

use crate::theme::{with_alpha, Theme};

/// Thickness of a bar.
const THICKNESS: f32 = 10.;
/// Space to keep clear for a bar beside the content: the bar plus a gap.
pub const GUTTER: f32 = 14.;
/// The thumb never gets shorter than this, so it stays easy to grab.
const MIN_THUMB: f32 = 24.;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    Vertical,
    Horizontal,
}

impl Axis {
    fn of(self, p: Point<Pixels>) -> f32 {
        f32::from(match self {
            Self::Vertical => p.y,
            Self::Horizontal => p.x,
        })
    }

    fn length(self, s: gpui::Size<Pixels>) -> f32 {
        f32::from(match self {
            Self::Vertical => s.height,
            Self::Horizontal => s.width,
        })
    }
}

/// Where the thumb sits on the track, in window pixels along the bar's axis.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Geometry {
    pub track_start: f32,
    pub track_length: f32,
    pub thumb_start: f32,
    pub thumb_length: f32,
    /// How far the content can scroll.
    pub max_scroll: f32,
}

impl Geometry {
    /// `viewport` is the visible length, `max_scroll` how far the content can
    /// scroll, `scrolled` how far it has (GPUI offsets are negative as you scroll;
    /// pass the positive distance). `None` when everything fits.
    pub fn new(
        viewport: f32,
        max_scroll: f32,
        scrolled: f32,
        track_start: f32,
        track_length: f32,
    ) -> Option<Self> {
        if max_scroll <= 0.5 || viewport <= 0. || track_length <= 0. {
            return None;
        }
        let thumb_length = (track_length * viewport / (viewport + max_scroll))
            .max(MIN_THUMB)
            .min(track_length);
        let travel = track_length - thumb_length;
        let fraction = (scrolled / max_scroll).clamp(0., 1.);
        Some(Self {
            track_start,
            track_length,
            thumb_start: track_start + travel * fraction,
            thumb_length,
            max_scroll,
        })
    }

    pub fn thumb_contains(&self, at: f32) -> bool {
        at >= self.thumb_start && at <= self.thumb_start + self.thumb_length
    }

    /// The scroll distance that puts the thumb's start at `thumb_start`.
    pub fn scroll_for_thumb_start(&self, thumb_start: f32) -> f32 {
        let travel = self.track_length - self.thumb_length;
        if travel <= 0. {
            return 0.;
        }
        ((thumb_start - self.track_start) / travel).clamp(0., 1.) * self.max_scroll
    }
}

/// True when the area tracked by `handle` can scroll along `axis`, as of the last
/// frame it was laid out.
pub fn can_scroll(handle: &ScrollHandle, axis: Axis) -> bool {
    axis.length(handle.max_offset()) > 0.5
}

/// A scrollbar for the area tracked by `handle`. `drag` remembers where the thumb
/// was grabbed while a drag is in progress, across frames. The bar is absolutely
/// positioned and sized across its axis; the caller places it.
pub fn scrollbar(
    id: &'static str,
    group: &'static str,
    axis: Axis,
    handle: ScrollHandle,
    drag: Rc<Cell<Option<f32>>>,
    theme: &Theme,
) -> Stateful<Div> {
    // Only take mouse input away from what lies underneath when there is
    // something to scroll.
    let scrollable = can_scroll(&handle, axis);
    let dragging = drag.get().is_some();
    let thumb_color = with_alpha(theme.muted, if dragging { 0.8 } else { 0.5 });

    let bar = div().id(id).absolute();
    let bar = match axis {
        Axis::Vertical => bar.w(px(THICKNESS)),
        Axis::Horizontal => bar.h(px(THICKNESS)),
    };
    bar.when(scrollable, |el| el.occlude())
        // Hidden until the pointer is over the scrolled area, but never mid-drag.
        // The bar blocks the pointer from reaching the area beneath it, so the
        // area stops counting as hovered when the pointer is on the bar itself:
        // the bar's own hover keeps it visible there.
        .when(!dragging, |el| {
            el.opacity(0.)
                .group_hover(group, |style| style.opacity(1.))
                .hover(|style| style.opacity(1.))
        })
        .child(
            canvas(
                |_, _, _| {},
                move |bounds, _, window, _| {
                    let Some(geometry) = geometry(&handle, axis, bounds) else {
                        return;
                    };
                    let thumb = match axis {
                        Axis::Vertical => Bounds::new(
                            point(bounds.left() + px(2.), px(geometry.thumb_start)),
                            size(bounds.size.width - px(4.), px(geometry.thumb_length)),
                        ),
                        Axis::Horizontal => Bounds::new(
                            point(px(geometry.thumb_start), bounds.top() + px(2.)),
                            size(px(geometry.thumb_length), bounds.size.height - px(4.)),
                        ),
                    };
                    window.paint_quad(fill(thumb, thumb_color).corner_radii(px(3.)));

                    let (down_handle, down_drag) = (handle.clone(), drag.clone());
                    window.on_mouse_event(move |e: &MouseDownEvent, phase, window, cx| {
                        if phase != DispatchPhase::Bubble
                            || e.button != MouseButton::Left
                            || !bounds.contains(&e.position)
                        {
                            return;
                        }
                        let at = axis.of(e.position);
                        let grab = if geometry.thumb_contains(at) {
                            at - geometry.thumb_start
                        } else {
                            // Clicking the track centres the thumb there.
                            let grab = geometry.thumb_length / 2.;
                            let distance = geometry.scroll_for_thumb_start(at - grab);
                            scroll_to(&down_handle, axis, distance);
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
                        let start = axis.of(e.position) - grab;
                        let distance = geometry.scroll_for_thumb_start(start);
                        scroll_to(&move_handle, axis, distance);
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

fn geometry(handle: &ScrollHandle, axis: Axis, track: Bounds<Pixels>) -> Option<Geometry> {
    Geometry::new(
        axis.length(handle.bounds().size),
        axis.length(handle.max_offset()),
        -axis.of(handle.offset()),
        axis.of(track.origin),
        axis.length(track.size),
    )
}

fn scroll_to(handle: &ScrollHandle, axis: Axis, distance: f32) {
    let offset = handle.offset();
    handle.set_offset(match axis {
        Axis::Vertical => point(offset.x, px(-distance)),
        Axis::Horizontal => point(px(-distance), offset.y),
    });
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
        // 400 px visible of 1600 px: a quarter-length thumb.
        let g = Geometry::new(400., 1200., 0., 100., 400.).unwrap();
        assert_eq!((g.thumb_start, g.thumb_length), (100., 100.));
        let g = Geometry::new(400., 1200., 600., 100., 400.).unwrap();
        assert_eq!(g.thumb_start, 250., "halfway along the 300 px of travel");
        let g = Geometry::new(400., 1200., 1200., 100., 400.).unwrap();
        assert_eq!(g.thumb_start, 400., "at the end");
    }

    #[test]
    fn long_lists_keep_a_grabbable_thumb() {
        let g = Geometry::new(400., 1_000_000., 0., 0., 400.).unwrap();
        assert_eq!(g.thumb_length, 24.);
    }

    #[test]
    fn dragging_maps_back_to_scroll_distance() {
        let g = Geometry::new(400., 1200., 0., 100., 400.).unwrap();
        assert_eq!(g.scroll_for_thumb_start(250.), 600.);
        assert_eq!(g.scroll_for_thumb_start(-50.), 0., "clamped at the start");
        assert_eq!(
            g.scroll_for_thumb_start(9_999.),
            1200.,
            "clamped at the end"
        );
        assert!(g.thumb_contains(150.) && !g.thumb_contains(250.));
    }
}
