//! The Channels sidebar: groups as they are in the file, click a channel to add
//! it to the view and again to remove it.

use gpui::{
    div, prelude::*, px, uniform_list, Context, Focusable, IntoElement, MouseButton, Window,
};

use crate::app::AppView;
use crate::icons::{icon, Icon};
use crate::scrollbar::{scrollbar, Axis, GUTTER};
use crate::theme::Theme;
use crate::ui::{button, divider, label};
use crate::ui_tooltip::Tooltip;

const ROW_HEIGHT: f32 = 38.;

#[derive(Clone, Copy)]
enum Row {
    Group(usize),
    Channel(usize, usize),
}

impl AppView {
    /// Visible rows: every group with a channel passing the filter, and its
    /// matching channels unless the group is collapsed.
    fn sidebar_rows(&self) -> Vec<Row> {
        let Some(file) = self.file() else {
            return Vec::new();
        };
        let mut rows = Vec::new();
        for (g, group) in file.groups.iter().enumerate() {
            let channels: Vec<usize> = group
                .channels
                .iter()
                .enumerate()
                .filter(|(_, c)| self.state.matches_filter(c))
                .map(|(i, _)| i)
                .collect();
            if channels.is_empty() {
                continue;
            }
            rows.push(Row::Group(g));
            if !self.collapsed_groups.contains(&group.name) {
                rows.extend(channels.into_iter().map(|c| Row::Channel(g, c)));
            }
        }
        rows
    }

    pub fn render_sidebar(
        &mut self,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let mut panel = div()
            .flex()
            .flex_col()
            .flex_none()
            .w(px(280.))
            .h_full()
            .bg(theme.panel);
        if self.file().is_none() {
            return panel.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .p(px(14.))
                    .child(
                        div()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child("Open a TDMS file"),
                    )
                    .child(label(
                        "Use the toolbar to select a .tdms file and inspect channels.",
                        theme.muted,
                    )),
            );
        }

        let row_count = self.sidebar_rows().len();
        panel = panel
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(7.))
                    .px(px(12.))
                    .pt(px(8.))
                    .pb(px(8.))
                    .child(
                        div()
                            .text_size(px(13.))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(theme.muted)
                            .child("Channels"),
                    )
                    .child(self.render_filter(theme, window, cx))
                    .child(
                        div()
                            .flex()
                            .gap(px(6.))
                            .child(
                                button("select-all", theme)
                                    .child("Select All")
                                    .on_click(cx.listener(|this, _, _, cx| this.select_all(cx))),
                            )
                            .child(
                                button("deselect-all", theme)
                                    .child("Deselect All")
                                    .on_click(cx.listener(|this, _, _, cx| this.deselect_all(cx))),
                            ),
                    ),
            )
            .child(divider(theme));

        let list = uniform_list(
            "channels",
            row_count,
            cx.processor(|this, range: std::ops::Range<usize>, _window, cx| {
                let theme = AppView::theme(cx);
                let rows = this.sidebar_rows();
                range
                    .filter_map(|i| rows.get(i).copied())
                    .map(|row| this.render_sidebar_row(row, &theme, cx))
                    .collect()
            }),
        )
        .track_scroll(&self.sidebar_scroll)
        .size_full()
        .py(px(4.));

        if row_count == 0 {
            panel = panel.child(
                div()
                    .flex_1()
                    .p(px(14.))
                    .child(label("No channels match the filter.", theme.muted)),
            );
        } else {
            let handle = self.sidebar_scroll.0.borrow().base_handle.clone();
            // The list stops short of a gutter on the right, which the scrollbar
            // sits in, so channel names and units never run under it.
            panel = panel.child(
                div()
                    .group("channel-list")
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .pr(px(GUTTER))
                    .child(list)
                    .child(
                        scrollbar(
                            "channels-scrollbar",
                            "channel-list",
                            Axis::Vertical,
                            handle,
                            self.sidebar_scrollbar_drag.clone(),
                            theme,
                        )
                        .top_0()
                        .bottom_0()
                        .right(px(2.)),
                    ),
            );
        }

        panel.child(divider(theme)).child(
            div()
                .px(px(12.))
                .py(px(6.))
                .child(label(self.state.selection_count_text(), theme.muted)),
        )
    }

    /// The channel filter. It sits with the list it narrows, outside the scrolling
    /// part, so it is always on screen.
    fn render_filter(
        &self,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let focused = self.filter_input.focus_handle(cx).is_focused(window);
        div()
            .id("filter")
            .flex()
            .items_center()
            .gap(px(6.))
            .h(px(26.))
            .px(px(8.))
            .rounded_full()
            .border_1()
            .border_color(if focused { theme.accent } else { theme.border })
            .bg(theme.input)
            // The icons are part of the field: clicking them keeps typing in it.
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    window.focus(&this.filter_input.focus_handle(cx), cx);
                    window.prevent_default();
                }),
            )
            .tooltip(|_, cx| {
                cx.new(|_| {
                    Tooltip(
                        "Show only matching channels. * stands for any text and ? for any one character."
                            .into(),
                    )
                })
                .into()
            })
            .child(icon(Icon::Search, theme.muted, 13.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(self.filter_input.clone()),
            )
            .when(!self.state.search_text.is_empty(), |el| {
                el.child(
                    div()
                        .id("clear-filter")
                        .flex_none()
                        .cursor_pointer()
                        .child(icon(Icon::Clear, theme.muted, 14.))
                        .on_click(cx.listener(|this, _, _, cx| this.clear_filter(cx))),
                )
            })
    }

    fn render_sidebar_row(
        &self,
        row: Row,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let file = self.file().expect("rows exist only with a file");
        let hover = theme.hover;
        match row {
            Row::Group(g) => {
                let group = &file.groups[g];
                let collapsed = self.collapsed_groups.contains(&group.name);
                let name = group.name.clone();
                div()
                    .id(("group", g))
                    .w_full()
                    .h(px(ROW_HEIGHT))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .px(px(10.))
                    .mx(px(4.))
                    .rounded(px(5.))
                    .cursor_pointer()
                    .hover(move |s| s.bg(hover))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if !this.collapsed_groups.remove(&name) {
                            this.collapsed_groups.insert(name.clone());
                        }
                        cx.notify();
                    }))
                    .child(icon(
                        if collapsed {
                            Icon::ChevronRight
                        } else {
                            Icon::ChevronDown
                        },
                        theme.muted,
                        10.,
                    ))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(group.name.clone()),
                    )
                    .child(label(group.channels.len().to_string(), theme.muted))
                    .into_any_element()
            }
            Row::Channel(g, c) => {
                let channel = &file.groups[g].channels[c];
                let selected = self.state.selected().contains(&channel.id);
                let color = theme.series(channel.color_index);
                let id = channel.id;
                div()
                    .id(("channel", id))
                    .w_full()
                    .h(px(ROW_HEIGHT))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .pl(px(28.))
                    .pr(px(10.))
                    .mx(px(4.))
                    .rounded(px(5.))
                    .cursor_pointer()
                    .hover(move |s| s.bg(hover))
                    .on_click(cx.listener(move |this, _, _, cx| this.toggle_channel(id, cx)))
                    .child(if selected {
                        icon(Icon::CircleCheck, color, 15.).into_any_element()
                    } else {
                        icon(Icon::Circle, theme.muted, 15.).into_any_element()
                    })
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .child(div().truncate().child(channel.name.clone()))
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(11.))
                                    .text_color(theme.muted)
                                    .child(format!(
                                        "{} • {} pts",
                                        channel.type_name(),
                                        channel.count_text()
                                    )),
                            ),
                    )
                    .children(
                        channel
                            .unit
                            .clone()
                            .map(|unit| label(unit, theme.muted).max_w(px(70.)).truncate()),
                    )
                    .into_any_element()
            }
        }
    }
}
