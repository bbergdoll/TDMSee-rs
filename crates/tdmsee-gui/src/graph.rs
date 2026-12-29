//! The graph view: header controls, legend, the plot, and the cursor readout.
//!
//! Two tools decide what the pointer does on the plot:
//!
//! - **Zoom**: drag a rectangle to zoom into it; click to zoom in or out by 2x
//!   around the clicked point (the zoom direction toggle picks which, Alt/Option
//!   inverts it); scroll to zoom around the pointer.
//! - **Pan**: drag to move the view; scroll to move along the x-axis.
//!
//! Zoom Mode decides whether zooming touches only x or both axes. Holding ⌘
//! (macOS) or Ctrl while scrolling zooms with either tool; Windows precision
//! touchpads report a pinch that way, so pinch-to-zoom works there.

use std::collections::HashSet;
use std::time::Instant;

use gpui::{
    canvas, div, prelude::*, px, ClickEvent, Context, CursorStyle, IntoElement, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, ScrollDelta, ScrollEvent, Window,
};

use crate::app::{AppView, Popup, ZoomAction};
use crate::chart::{self, Domain, Frame};
use crate::icons::{icon, Icon};
use crate::settings::{ChartTool, ZoomDirection};
use crate::theme::Theme;
use crate::ui::{button, enabled, icon_button, label, segment, segmented};

/// Zoom factor of one click with the Zoom tool.
const CLICK_ZOOM: f64 = 2.0;
/// Zoom factor per scroll-wheel line.
const LINE_ZOOM: f64 = 1.15;
/// Zoom per pixel of precise (trackpad) scrolling, as an exponent.
const PIXEL_ZOOM: f64 = 0.004;
/// Share of the visible width one scroll-wheel line pans.
const LINE_PAN: f64 = 0.05;
/// A press that moves less than this (in pixels) is a click, not a drag.
const CLICK_SLOP: f32 = 4.;

impl AppView {
    pub fn render_graph(
        &mut self,
        theme: &Theme,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let plotted = self.state.filtered_selected_channels();
        let units: HashSet<String> = plotted
            .iter()
            .map(|c| c.unit.clone().unwrap_or("Unitless".into()))
            .collect();
        let unit_title = if units.len() == 1 {
            units.into_iter().next().unwrap()
        } else {
            "Mixed Units".into()
        };
        let identity: Vec<_> = {
            let mut ids: Vec<_> = plotted.iter().map(|c| c.id).collect();
            ids.sort_unstable();
            ids
        };

        let (series, x, y) = self.chart_domains(cx);
        self.chart.shortest_x = chart::shortest_x_extent(&series);
        self.chart.sync(identity, x, y);
        let style = self.settings.chart_style;
        let cursor_on = self.settings.cursor_enabled;
        let tool = self.settings.chart_tool;
        let direction = self.settings.zoom_direction;

        let tools = segmented(theme)
            .child(
                segment("tool-zoom", tool == ChartTool::Zoom, theme)
                    .child(icon(Icon::ZoomIn, theme.text, 13.))
                    .child("Zoom")
                    .on_click(
                        cx.listener(|this, _, _, cx| this.set_chart_tool(ChartTool::Zoom, cx)),
                    ),
            )
            .child(
                segment("tool-pan", tool == ChartTool::Pan, theme)
                    .child(icon(Icon::Move, theme.text, 13.))
                    .child("Pan")
                    .on_click(
                        cx.listener(|this, _, _, cx| this.set_chart_tool(ChartTool::Pan, cx)),
                    ),
            );

        // Which way a click zooms. It only applies to the Zoom tool, so with Pan it
        // stays in place but dimmed, rather than moving the controls around it.
        let zooming = tool == ChartTool::Zoom;
        let direction_segment = |id: &'static str, kind: Icon, value: ZoomDirection| {
            let item = segment(id, direction == value, theme)
                .px(px(7.))
                .child(icon(kind, theme.text, 14.));
            enabled(item, zooming).when(zooming, |el| {
                el.on_click(cx.listener(move |this, _, _, cx| this.set_zoom_direction(value, cx)))
            })
        };
        let directions = segmented(theme)
            .child(direction_segment(
                "zoom-dir-in",
                Icon::ZoomIn,
                ZoomDirection::In,
            ))
            .child(direction_segment(
                "zoom-dir-out",
                Icon::ZoomOut,
                ZoomDirection::Out,
            ));

        let header = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(8.))
            .child(
                div()
                    .text_size(px(14.))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(unit_title),
            )
            .child(div().flex_1())
            .when(x.is_some(), |el| el.child(tools).child(directions))
            .child(
                button("zoom-mode", theme)
                    .child(format!("Zoom Axes: {}", self.settings.zoom_mode.label()))
                    .child(icon(Icon::ChevronDown, theme.muted, 10.))
                    .on_click(cx.listener(|this, e: &ClickEvent, _, cx| {
                        this.toggle_popup(Popup::ZoomMode, e.position(), cx)
                    })),
            )
            .child(
                button("chart-style", theme)
                    .child(style.label())
                    .child(icon(Icon::ChevronDown, theme.muted, 10.))
                    .on_click(cx.listener(|this, e: &ClickEvent, _, cx| {
                        this.toggle_popup(Popup::ChartStyle, e.position(), cx)
                    })),
            )
            .when(x.is_some(), |el| {
                el.child(
                    button("cursor", theme)
                        .when(cursor_on, |b| b.bg(theme.accent_soft))
                        .child(icon(Icon::Cursor, theme.text, 13.))
                        .child(if cursor_on { "Cursor On" } else { "Cursor Off" })
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_cursor(cx))),
                )
                .child(
                    enabled(
                        icon_button("undo-zoom", Icon::Undo, theme),
                        self.chart.can_undo(),
                    )
                    .when(self.chart.can_undo(), |el| {
                        el.on_click(cx.listener(|this, _, _, cx| this.undo_zoom(false, cx)))
                    })
                    .tooltip(|_, cx| {
                        cx.new(|_| crate::ui_tooltip::Tooltip("Undo the last zoom or pan".into()))
                            .into()
                    }),
                )
                .child(
                    button("reset-zoom", theme)
                        .child("Reset")
                        .on_click(cx.listener(|this, _, _, cx| this.zoom(ZoomAction::Reset, cx))),
                )
            });

        let legend = div()
            .flex()
            .flex_wrap()
            .gap(px(14.))
            .children(series.iter().map(|s| {
                div()
                    .flex()
                    .items_center()
                    .gap(px(5.))
                    .child(div().size(px(9.)).rounded_full().bg(s.color))
                    .child(label(s.label.clone(), theme.text))
                    .children(s.placement.note.map(|note| label(note, theme.muted)))
            }));

        let pointer = match tool {
            ChartTool::Zoom => CursorStyle::Crosshair,
            ChartTool::Pan if self.chart.pan_start.is_some() => CursorStyle::ClosedHand,
            ChartTool::Pan => CursorStyle::OpenHand,
        };

        let plot: gpui::AnyElement = match (x, y) {
            (Some(x), Some(y)) => {
                let frame = Frame {
                    series: series.clone(),
                    x: self.chart.visible_x(x),
                    y: self.chart.visible_y_range(y),
                    style,
                    cursor_x: self.chart.cursor_x,
                    selection: self.chart.drag_start.zip(self.chart.drag_current),
                    zoom_mode: self.settings.zoom_mode,
                    theme: *theme,
                    plot_bounds: self.chart.plot_bounds.clone(),
                };
                div()
                    .id("plot")
                    .flex_1()
                    .min_h(px(260.))
                    .cursor(pointer)
                    .child(
                        canvas(
                            |_, _, _| {},
                            move |bounds, _, window, cx| chart::paint(frame, bounds, window, cx),
                        )
                        .size_full(),
                    )
                    .on_mouse_down(MouseButton::Left, cx.listener(Self::plot_down))
                    .on_mouse_move(cx.listener(Self::plot_move))
                    .on_mouse_up(MouseButton::Left, cx.listener(Self::plot_up))
                    .on_mouse_up_out(MouseButton::Left, cx.listener(Self::plot_up))
                    .on_scroll(cx.listener(Self::plot_scroll))
                    .into_any_element()
            }
            _ => div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .child(label(
                    if self.loading.active {
                        "Loading…"
                    } else {
                        "No numeric data to plot in this window."
                    },
                    theme.muted,
                ))
                .into_any_element(),
        };

        let readout = self.chart.cursor_x.map(|cx_value| {
            div()
                .flex()
                .flex_col()
                .gap(px(3.))
                .p(px(8.))
                .rounded(px(8.))
                .bg(theme.panel)
                .border_1()
                .border_color(theme.border)
                .child(label(format!("Time: {cx_value:.6} s"), theme.muted))
                .children(series.iter().filter_map(|s| {
                    let value = s.y_at(cx_value)?;
                    Some(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .child(div().size(px(8.)).rounded_full().bg(s.color))
                            .child(label(s.label.clone(), theme.text))
                            .child(div().flex_1())
                            .child(label(format!("{value:.6}"), theme.text)),
                    )
                }))
        });

        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .gap(px(8.))
            .p(px(14.))
            .child(header)
            .child(legend)
            .child(plot)
            .children(readout)
    }

    fn inside_plot(&self, position: gpui::Point<gpui::Pixels>) -> bool {
        self.chart
            .plot_bounds
            .get()
            .is_some_and(|b| b.contains(&position))
    }

    fn plot_down(&mut self, event: &MouseDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if !self.inside_plot(event.position) {
            return;
        }
        match self.settings.chart_tool {
            ChartTool::Zoom => {
                self.chart.drag_start = Some(event.position);
                self.chart.drag_current = Some(event.position);
            }
            ChartTool::Pan => self.chart.begin_pan(event.position),
        }
        cx.notify();
    }

    fn plot_move(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        let pressed = event.pressed_button == Some(MouseButton::Left);
        let (_, x, y) = self.chart_domains(cx);
        let (Some(x), Some(y)) = (x, y) else { return };
        if pressed && self.chart.pan_start.is_some() {
            self.chart.pan_to(event.position, x, y);
            cx.notify();
        } else if pressed && self.chart.drag_start.is_some() {
            self.chart.drag_current = Some(event.position);
            cx.notify();
        } else if self.move_cursor(event.position, x, y) {
            cx.notify();
        }
    }

    /// Puts the cursor readout, when it is on, under a pointer inside the plot.
    /// Returns whether it did.
    fn move_cursor(&mut self, pointer: gpui::Point<gpui::Pixels>, x: Domain, y: Domain) -> bool {
        let follows = self.settings.cursor_enabled && self.inside_plot(pointer);
        if follows {
            self.chart.cursor_x = self.chart.value_at(pointer, x, y).map(|v| v.0);
        }
        follows
    }

    fn plot_up(&mut self, event: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(pan) = self.chart.pan_start.take() {
            self.chart.record_undo(pan.viewport);
            cx.notify();
            return;
        }
        let Some(start) = self.chart.drag_start.take() else {
            return;
        };
        self.chart.drag_current = None;
        let (_, x, y) = self.chart_domains(cx);
        let (Some(x), Some(y)) = (x, y) else { return };
        let end = event.position;
        let before = self.chart.viewport();
        let is_click = f32::from((end.x - start.x).abs()) < CLICK_SLOP
            && f32::from((end.y - start.y).abs()) < CLICK_SLOP;
        if is_click {
            // A click zooms around the clicked point; Alt/Option inverts the direction.
            let zoom_in =
                (self.settings.zoom_direction == ZoomDirection::In) != event.modifiers.alt;
            let factor = if zoom_in { CLICK_ZOOM } else { 1. / CLICK_ZOOM };
            if let Some(at) = self.chart.fraction_at(start) {
                self.chart
                    .zoom_at(factor, at, x, y, self.settings.zoom_mode);
            }
        } else {
            self.chart
                .zoom_to_selection(start, end, x, y, self.settings.zoom_mode);
        }
        self.chart.record_undo(before);
        cx.notify();
    }

    fn plot_scroll(&mut self, event: &ScrollEvent, _: &mut Window, cx: &mut Context<Self>) {
        let (_, x, y) = self.chart_domains(cx);
        let (Some(x), Some(y)) = (x, y) else { return };
        let Some(at) = self.chart.fraction_at(event.position) else {
            return;
        };
        // Wheels report lines; trackpads report precise pixel deltas. Positive y
        // is the wheel turned away from the user (or two fingers pushed up).
        let (dx, dy, precise) = match event.delta {
            ScrollDelta::Pixels(p) => (f64::from(f32::from(p.x)), f64::from(f32::from(p.y)), true),
            ScrollDelta::Lines(l) => (f64::from(l.x), f64::from(l.y), false),
        };
        let before = self.chart.viewport();
        let zooms = self.settings.chart_tool == ChartTool::Zoom || event.modifiers.secondary(cx);
        if zooms {
            if dy == 0. {
                return;
            }
            let factor = if precise {
                (dy * PIXEL_ZOOM).exp()
            } else {
                LINE_ZOOM.powf(dy)
            };
            self.chart
                .zoom_at(factor, at, x, y, self.settings.zoom_mode);
        } else {
            // Pan tool: whichever way the wheel or fingers move, the view moves
            // along x. Turning the wheel towards you moves later in the data.
            let d = if dx.abs() > dy.abs() { dx } else { dy };
            let fraction = if precise {
                let width = self
                    .chart
                    .plot_bounds
                    .get()
                    .map_or(1., |b| f64::from(f32::from(b.size.width)));
                -d / width.max(1.)
            } else {
                -d * LINE_PAN
            };
            self.chart.scroll_by(fraction, x);
        }
        self.chart.record_scroll_undo(before, Instant::now());
        // The data moved under a still pointer, so the cursor has to catch up.
        self.move_cursor(event.position, x, y);
        cx.notify();
    }
}
