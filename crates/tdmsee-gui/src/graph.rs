//! The graph view: header controls, legend, the plot, and the cursor readout.
//!
//! Dragging selects a region to zoom into (x-only or x and y, per Zoom Mode);
//! scrolling pans along the dominant axis, and scrolling with the platform
//! modifier (⌘ or Ctrl) zooms, standing in for the trackpad pinch on macOS.

use std::collections::HashSet;

use gpui::{
    canvas, div, prelude::*, px, ClickEvent, Context, IntoElement, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, ScrollDelta, ScrollWheelEvent, Window,
};

use crate::app::{AppView, Popup, ZoomAction};
use crate::chart::{self, Frame};
use crate::icons::{icon, Icon};
use crate::theme::Theme;
use crate::ui::{button, icon_button, label};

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
        self.chart.sync(identity, x, y);
        let style = self.settings.chart_style;
        let cursor_on = self.settings.cursor_enabled;

        let header = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(
                div()
                    .text_size(px(14.))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(unit_title),
            )
            .child(div().flex_1())
            .child(
                button("chart-style", theme)
                    .child(style.label())
                    .child(icon(Icon::ChevronDown, theme.muted, 10.))
                    .on_click(cx.listener(|this, e: &ClickEvent, _, cx| {
                        this.toggle_popup(Popup::ChartStyle, e.position(), cx)
                    })),
            )
            .child(
                button("zoom-mode", theme)
                    .child(format!("Zoom: {}", self.settings.zoom_mode.label()))
                    .child(icon(Icon::ChevronDown, theme.muted, 10.))
                    .on_click(cx.listener(|this, e: &ClickEvent, _, cx| {
                        this.toggle_popup(Popup::ZoomMode, e.position(), cx)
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
                    icon_button("zoom-out", Icon::ZoomOut, theme)
                        .on_click(cx.listener(|this, _, _, cx| this.zoom(ZoomAction::Out, cx))),
                )
                .child(
                    icon_button("zoom-in", Icon::ZoomIn, theme)
                        .on_click(cx.listener(|this, _, _, cx| this.zoom(ZoomAction::In, cx))),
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
            }));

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
                    .on_scroll_wheel(cx.listener(Self::plot_scroll))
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
        if self.inside_plot(event.position) {
            self.chart.drag_start = Some(event.position);
            self.chart.drag_current = Some(event.position);
            cx.notify();
        }
    }

    fn plot_move(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.chart.drag_start.is_some() && event.pressed_button == Some(MouseButton::Left) {
            self.chart.drag_current = Some(event.position);
            cx.notify();
        } else if self.settings.cursor_enabled && self.inside_plot(event.position) {
            // The cursor readout follows the pointer across the plot.
            let (_, x, y) = self.chart_domains(cx);
            if let (Some(x), Some(y)) = (x, y) {
                self.chart.cursor_x = self.chart.value_at(event.position, x, y).map(|v| v.0);
                cx.notify();
            }
        }
    }

    fn plot_up(&mut self, event: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        let Some(start) = self.chart.drag_start.take() else {
            return;
        };
        self.chart.drag_current = None;
        let (_, x, y) = self.chart_domains(cx);
        let (Some(x), Some(y)) = (x, y) else { return };
        let end = event.position;
        let small =
            f32::from((end.x - start.x).abs()) < 4. && f32::from((end.y - start.y).abs()) < 4.;
        if small {
            // Too small to be a deliberate selection: a click places the cursor.
            if self.settings.cursor_enabled {
                self.chart.cursor_x = self.chart.value_at(end, x, y).map(|v| v.0);
            }
        } else {
            self.chart
                .zoom_to_selection(start, end, x, y, self.settings.zoom_mode);
        }
        cx.notify();
    }

    fn plot_scroll(&mut self, event: &ScrollWheelEvent, _: &mut Window, cx: &mut Context<Self>) {
        let (_, x, y) = self.chart_domains(cx);
        let (Some(x), Some(y)) = (x, y) else { return };
        let (dx, dy) = match event.delta {
            ScrollDelta::Pixels(p) => (f64::from(f32::from(p.x)), f64::from(f32::from(p.y))),
            ScrollDelta::Lines(l) => (f64::from(l.x) * 20., f64::from(l.y) * 20.),
        };
        if event.modifiers.secondary() {
            self.chart
                .zoom_by((dy * 0.01).exp(), x, y, self.settings.zoom_mode);
        } else if dy.abs() > dx.abs() && dy.abs() > 0.01 {
            self.chart.pan_y(dy, y);
        } else if dx.abs() > 0.01 {
            self.chart.pan_x(dx, x);
        }
        cx.notify();
    }
}
