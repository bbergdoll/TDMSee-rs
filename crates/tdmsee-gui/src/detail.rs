//! The detail area: analysis tabs, the table or graph, and the read window bar.

use gpui::{
    canvas, div, fill, point, prelude::*, px, size, uniform_list, Bounds, ClickEvent, Context,
    Focusable, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Window,
};
use tdms::format::fixed;
use tdms::{ChannelModel, DataType, TimeZone};

use crate::app::{AppView, Popup};
use crate::icons::{icon, Icon};
use crate::scrollbar::{can_scroll, scrollbar, Axis, GUTTER};
use crate::settings::RowLabel;
use crate::state::{column_groups, ViewMode};
use crate::theme::{with_alpha, Theme};
use crate::ui::{button, divider, enabled, icon_button, label};

const COLUMN_WIDTH: f32 = 176.;
/// Local times end in their UTC offset, which does not fit the usual width.
const LOCAL_TIME_COLUMN_WIDTH: f32 = 220.;
const TABLE_ROW_HEIGHT: f32 = 22.;
/// Fixed so the table's vertical scrollbar can start just below it.
const TABLE_HEADER_HEIGHT: f32 = 76.;
/// A window can be a millionth of the file; keep it visible and grabbable anyway.
const MIN_SCRUBBER_WINDOW: f32 = 8.;

impl AppView {
    pub fn render_detail(
        &mut self,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let has_file = self.file().is_some();
        let opening = self.loading.opening;
        let content: gpui::AnyElement = if !has_file && !opening {
            empty_state(
                "No File Loaded",
                "Select a TDMS file to begin.",
                Some(
                    button("open-empty", theme)
                        .bg(theme.accent)
                        .text_color(gpui::white())
                        .child("Open File…")
                        .on_click(cx.listener(|this, _, _, cx| this.prompt_open(cx))),
                ),
                theme,
            )
        } else if opening {
            div().into_any_element()
        } else if self.state.selected().is_empty() {
            empty_state(
                "No Channels Selected",
                "Select one or more channels to view data.",
                None,
                theme,
            )
        } else if self.state.filtered_selected_channels().is_empty() {
            empty_state(
                "No Channels Match Filter",
                "Adjust the channel filter to show selected channels.",
                None,
                theme,
            )
        } else {
            match self.state.view_mode() {
                ViewMode::Table => self.render_table(theme, cx).into_any_element(),
                ViewMode::Graph => self.render_graph(theme, window, cx).into_any_element(),
            }
        };

        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .h_full()
            .when(has_file, |el| {
                el.child(self.render_tabs(theme, cx)).child(divider(theme))
            })
            .child(div().flex().flex_col().flex_1().min_h_0().child(content))
            .when(has_file, |el| {
                el.child(divider(theme))
                    .child(self.render_window_bar(theme, cx))
            })
    }

    // MARK: tabs

    fn render_tabs(&mut self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let closable = self.state.tabs.len() > 1;
        let mut row = div()
            .id("tabs")
            .flex()
            .items_center()
            .gap(px(6.))
            .flex_1()
            .overflow_x_scroll();
        for tab in self.state.tabs.clone() {
            let id = tab.id;
            let active = id == self.state.active_tab;
            let mut item = div().flex().flex_none().items_center().gap(px(4.));
            if self.renaming_tab == Some(id) {
                item = item.child(div().w(px(150.)).child(self.rename_input.clone()));
            } else {
                let hover = theme.hover;
                item = item.child(
                    div()
                        .id(("tab", id))
                        .px(px(12.))
                        .py(px(5.))
                        .rounded_full()
                        .text_size(px(12.))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .bg(if active {
                            theme.accent_soft
                        } else {
                            theme.control
                        })
                        .cursor_pointer()
                        .hover(move |s| s.bg(hover))
                        .child(tab.title.clone())
                        .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                            // Double-click renames, as desktop tabs do.
                            if event.click_count() >= 2 {
                                this.start_rename(id, window, cx);
                            } else {
                                this.activate_tab(id, cx);
                            }
                        }))
                        .on_mouse_down(
                            MouseButton::Right,
                            cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                                this.toggle_popup(Popup::TabMenu(id), event.position, cx)
                            }),
                        ),
                );
            }
            if closable {
                item = item.child(
                    icon_button(("close-tab", id), Icon::Close, theme)
                        .size(px(18.))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.state.close_tab(id);
                            this.load_selected(cx);
                            cx.notify();
                        })),
                );
            }
            row = row.child(item);
        }
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.))
            .px(px(10.))
            .py(px(7.))
            .bg(theme.panel)
            .child(row)
            .child(
                icon_button("add-tab", Icon::Plus, theme).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.state.add_tab();
                        cx.notify();
                    },
                )),
            )
    }

    pub fn start_rename(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.state.tabs.iter().find(|t| t.id == id) else {
            return;
        };
        let title = tab.title.clone();
        self.renaming_tab = Some(id);
        self.rename_input
            .update(cx, |input, cx| input.set_text(title, cx));
        let handle = self.rename_input.read(cx).focus_handle(cx);
        window.focus(&handle, cx);
        cx.notify();
    }

    // MARK: table

    fn render_table(&mut self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let channels: Vec<_> = self
            .state
            .filtered_selected_channels()
            .into_iter()
            .cloned()
            .collect();
        let row_count = channels
            .iter()
            .filter_map(|c| self.state.channel_data.get(&c.id))
            .map(|w| w.len())
            .max()
            .unwrap_or(0);
        let zone = self.settings.time_zone;
        let groups = column_groups(
            self.settings.row_label,
            &channels.iter().collect::<Vec<_>>(),
        );
        let width = groups
            .iter()
            .map(|g| row_label_width(g.times.kind(), zone))
            .chain(channels.iter().map(|c| column_width(c, zone)))
            .sum::<f32>();

        let mut header = div()
            .flex()
            .flex_none()
            .h(px(TABLE_HEADER_HEIGHT))
            .py(px(6.))
            .bg(theme.panel);
        for (i, group) in groups.iter().enumerate() {
            let detail = |text: String| {
                div()
                    .px(px(8.))
                    .text_size(px(10.))
                    .text_color(theme.muted)
                    .child(text)
            };
            header = header.child(
                div()
                    .flex()
                    .flex_col()
                    .items_start()
                    .w(px(row_label_width(group.times.kind(), zone)))
                    .child(
                        button(("row-label", i), theme)
                            .max_w_full()
                            .bg(gpui::transparent_black())
                            .px(px(8.))
                            .child(group.times.kind().label())
                            .child(icon(Icon::ChevronDown, theme.muted, 10.))
                            .on_click(cx.listener(|this, event: &ClickEvent, _, cx| {
                                this.toggle_popup(Popup::RowLabel, event.position(), cx)
                            })),
                    )
                    .children(group.rate.map(|rate| detail(format!("{rate:.2} Hz"))))
                    .children(group.note.map(|note| detail(note.into()))),
            );
            for c in group.channels.iter().map(|&i| &channels[i]) {
                // Group above the channel name: names are only unique within a group.
                header = header.child(
                    div()
                        .flex()
                        .flex_col()
                        .w(px(column_width(c, zone) - 4.))
                        .mr(px(4.))
                        .px(px(8.))
                        .py(px(5.))
                        .rounded(px(4.))
                        .bg(with_alpha(theme.series(c.color_index), 0.12))
                        .child(
                            div()
                                .text_size(px(10.))
                                .text_color(theme.muted)
                                .truncate()
                                .child(c.group.clone()),
                        )
                        .child(div().text_size(px(12.)).truncate().child(c.name.clone()))
                        .child(
                            div()
                                .text_size(px(10.))
                                .text_color(theme.muted)
                                .truncate()
                                .child(c.unit.clone().unwrap_or(" ".into())),
                        ),
                );
            }
        }

        let list = uniform_list(
            "table",
            row_count,
            cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                let theme = AppView::theme(cx);
                let channels = this.state.filtered_selected_channels();
                let start = this.state.read_start;
                let zone = this.settings.time_zone;
                // Each group's labels stop with its longest channel.
                let groups: Vec<_> = column_groups(this.settings.row_label, &channels)
                    .into_iter()
                    .map(|group| {
                        let rows = group
                            .channels
                            .iter()
                            .filter_map(|&i| this.state.channel_data.get(&channels[i].id))
                            .map(|w| w.len())
                            .max()
                            .unwrap_or(0);
                        (group, rows)
                    })
                    .collect();
                let several = groups.len() > 1;
                range
                    .map(|i| {
                        let mut row = div()
                            .flex()
                            .w_full()
                            .h(px(TABLE_ROW_HEIGHT))
                            .items_center()
                            .text_size(px(12.))
                            .border_b_1()
                            .border_color(theme.row_alt)
                            .when(i % 2 == 1, |el| el.bg(theme.row_alt));
                        for (group, rows) in &groups {
                            row = row.child(
                                div()
                                    .w(px(row_label_width(group.times.kind(), zone)))
                                    .h_full()
                                    .flex()
                                    .items_center()
                                    .px(px(8.))
                                    // Told apart from the values around them.
                                    .when(several, |el| el.text_color(theme.muted))
                                    .when(i < *rows, |el| {
                                        el.child(group.times.text(start + i, zone))
                                    }),
                            );
                            for c in group.channels.iter().map(|&i| channels[i]) {
                                let text = this
                                    .state
                                    .channel_data
                                    .get(&c.id)
                                    .and_then(|w| match w.text(i, zone) {
                                        Some(text) => Some(text.replace(['\n', '\r', '\t'], " ")),
                                        None => w.values.get(i).map(|v| fixed(*v, 6)),
                                    })
                                    .unwrap_or_default();
                                row = row.child(
                                    div()
                                        .w(px(column_width(c, zone)))
                                        .px(px(8.))
                                        .truncate()
                                        .child(text),
                                );
                            }
                        }
                        row
                    })
                    .collect()
            }),
        )
        .track_scroll(&self.table_scroll)
        .flex_1();

        // Header and rows share one horizontal scroll, so they cannot drift apart.
        // The scrollbars sit outside it, in gutters the content never enters: the
        // vertical one beside the rows, the horizontal one along the bottom when the
        // columns are wider than the view.
        let horizontal = self.table_hscroll.clone();
        let wide = can_scroll(&horizontal, Axis::Horizontal);
        let rows = self.table_scroll.0.borrow().base_handle.clone();
        let bottom_gutter = if wide { GUTTER } else { 0. };
        div()
            .group("data-table")
            .relative()
            .flex_1()
            .min_h_0()
            .pr(px(GUTTER))
            .pb(px(bottom_gutter))
            .child(
                div()
                    .id("table-scroll")
                    .size_full()
                    .overflow_x_scroll()
                    .track_scroll(&horizontal)
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .h_full()
                            .w(px(width.max(400.)))
                            .child(header)
                            .child(divider(theme))
                            .child(list),
                    ),
            )
            .child(
                scrollbar(
                    "table-rows-scrollbar",
                    "data-table",
                    Axis::Vertical,
                    rows,
                    self.table_vbar_drag.clone(),
                    theme,
                )
                .top(px(TABLE_HEADER_HEIGHT + 1.))
                .bottom(px(bottom_gutter))
                .right(px(2.)),
            )
            .when(wide, |el| {
                el.child(
                    scrollbar(
                        "table-columns-scrollbar",
                        "data-table",
                        Axis::Horizontal,
                        horizontal,
                        self.table_hbar_drag.clone(),
                        theme,
                    )
                    .left_0()
                    .right(px(GUTTER))
                    .bottom(px(2.)),
                )
            })
    }

    // MARK: read window bar

    fn render_window_bar(&mut self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let total = self.state.max_selected_samples();
        let has_data = total > 0;
        let busy = self.loading.active;
        let count = self.state.read_count.max(1);
        let scrubbable = has_data && !busy;

        let can_start = has_data && !busy && self.state.read_start != 0;
        let can_end = has_data && !busy && self.state.can_navigate_forward();
        let can_back = self.state.can_navigate_back() && !busy;
        let can_forward = self.state.can_navigate_forward() && !busy;

        let scrubber = {
            let bounds_cell = self.scrubber_bounds.clone();
            let draft = self.draft_start;
            let dragging = self.scrub_anchor.is_some();
            let (track, accent) = (theme.control, theme.accent);
            let muted = theme.muted;
            div()
                .id("scrubber")
                .flex_1()
                .h(px(16.))
                .when(!scrubbable, |el| el.opacity(0.45))
                .child(
                    canvas(
                        move |bounds, _, _| bounds_cell.set(Some(bounds)),
                        move |bounds, _, window, _| {
                            let width = f32::from(bounds.size.width).max(1.);
                            window.paint_quad(fill(bounds, track).corner_radii(px(8.)));
                            let (w, x) = if total == 0 {
                                (width, 0.)
                            } else {
                                let per_px = total as f32 / width;
                                let w = (count.min(total) as f32 / per_px)
                                    .max(MIN_SCRUBBER_WINDOW)
                                    .min(width);
                                let x = (draft.min(total.saturating_sub(count)) as f32 / per_px)
                                    .clamp(0., width - w);
                                (w, x)
                            };
                            let color = if !scrubbable {
                                with_alpha(muted, 0.4)
                            } else if dragging {
                                with_alpha(accent, 0.9)
                            } else {
                                with_alpha(accent, 0.7)
                            };
                            let rect = Bounds::new(
                                point(bounds.left() + px(x), bounds.top()),
                                size(px(w), bounds.size.height),
                            );
                            window.paint_quad(fill(rect, color).corner_radii(px(8.)));
                        },
                    )
                    .size_full(),
                )
                .when(scrubbable, |el| {
                    el.on_mouse_down(MouseButton::Left, cx.listener(Self::scrub_down))
                        .on_mouse_move(cx.listener(Self::scrub_move))
                        .on_mouse_up(MouseButton::Left, cx.listener(Self::scrub_up))
                        .on_mouse_up_out(MouseButton::Left, cx.listener(Self::scrub_up))
                })
        };

        let summary = self.state.window_summary(self.draft_start);
        div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(6.))
            .px(px(16.))
            .py(px(8.))
            .bg(theme.panel)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        enabled(icon_button("jump-start", Icon::JumpStart, theme), can_start).when(
                            can_start,
                            |el| {
                                el.on_click(cx.listener(|this, _, _, cx| {
                                    if this.state.jump_to_start() {
                                        this.window_changed(cx);
                                    }
                                }))
                            },
                        ),
                    )
                    .child(scrubber)
                    .child(
                        enabled(icon_button("jump-end", Icon::JumpEnd, theme), can_end).when(
                            can_end,
                            |el| {
                                el.on_click(cx.listener(|this, _, _, cx| {
                                    if this.state.jump_to_end() {
                                        this.window_changed(cx);
                                    }
                                }))
                            },
                        ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(10.))
                    .child(label("Start", theme.muted))
                    .child(div().w(px(100.)).child(self.start_input.clone()))
                    .child(label("Points", theme.muted))
                    .child(div().w(px(90.)).child(self.points_input.clone()))
                    .child(icon_button("presets", Icon::ChevronUpDown, theme).on_click(
                        cx.listener(|this, event: &ClickEvent, _, cx| {
                            this.toggle_popup(Popup::SizePresets, event.position(), cx)
                        }),
                    ))
                    .child(
                        button("apply", theme)
                            .text_color(theme.accent)
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child("Apply")
                            .on_click(cx.listener(|this, _, _, cx| this.commit_window_fields(cx))),
                    )
                    .child(
                        div()
                            .flex()
                            .child(
                                enabled(
                                    icon_button("prev-window", Icon::ChevronLeft, theme),
                                    can_back,
                                )
                                .when(can_back, |el| {
                                    el.on_click(cx.listener(|this, _, _, cx| {
                                        this.state.navigate_back();
                                        this.window_changed(cx);
                                    }))
                                }),
                            )
                            .child(
                                enabled(
                                    icon_button("next-window", Icon::ChevronRight, theme),
                                    can_forward,
                                )
                                .when(can_forward, |el| {
                                    el.on_click(cx.listener(|this, _, _, cx| {
                                        this.state.navigate_forward();
                                        this.window_changed(cx);
                                    }))
                                }),
                            ),
                    )
                    .child(div().flex_1())
                    .children(summary.map(|s| label(s, theme.muted))),
            )
    }

    /// Samples per pixel of the scrubber track, and the track's left edge.
    fn scrub_scale(&self) -> Option<(f32, f32)> {
        let bounds = self.scrubber_bounds.get()?;
        let total = self.state.max_selected_samples();
        (total > 0).then(|| {
            (
                total as f32 / f32::from(bounds.size.width).max(1.),
                f32::from(bounds.left()),
            )
        })
    }

    fn clamp_start(&self, start: i64) -> usize {
        let last = self
            .state
            .max_selected_samples()
            .saturating_sub(self.state.read_count.max(1));
        start.clamp(0, last as i64) as usize
    }

    fn scrub_down(&mut self, event: &MouseDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let Some((per_px, left)) = self.scrub_scale() else {
            return;
        };
        let x = f32::from(event.position.x);
        // Pressing outside the window centres it under the pointer first, so a plain
        // click on the track means "show me that part of the file".
        let pressed = ((x - left) * per_px) as i64;
        let count = self.state.read_count.max(1) as i64;
        let start = self.clamp_start(self.draft_start as i64) as i64;
        let visible = (MIN_SCRUBBER_WINDOW * per_px).max(count as f32) as i64;
        if pressed < start || pressed > start + visible {
            self.draft_start = self.clamp_start(pressed - count / 2);
        }
        self.scrub_anchor = Some((x, self.draft_start));
        self.start_input
            .update(cx, |i, cx| i.set_text(self.draft_start.to_string(), cx));
        cx.notify();
    }

    fn scrub_move(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        let (Some((anchor_x, anchor_start)), Some((per_px, _))) =
            (self.scrub_anchor, self.scrub_scale())
        else {
            return;
        };
        if event.pressed_button != Some(MouseButton::Left) {
            return;
        }
        let moved = ((f32::from(event.position.x) - anchor_x) * per_px).round() as i64;
        self.draft_start = self.clamp_start(anchor_start as i64 + moved);
        let draft = self.draft_start;
        self.start_input
            .update(cx, |i, cx| i.set_text(draft.to_string(), cx));
        cx.notify();
    }

    /// The file is only re-read when the drag ends.
    fn scrub_up(&mut self, _: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.scrub_anchor.take().is_none() {
            return;
        }
        let count = self.state.read_count;
        if self.state.commit_window(self.draft_start, count) {
            self.window_changed(cx);
        } else {
            cx.notify();
        }
    }
}

fn row_label_width(label: RowLabel, zone: TimeZone) -> f32 {
    match (label, zone) {
        (RowLabel::Index, _) => 96.,
        (RowLabel::ElapsedTime, _) => 130.,
        (RowLabel::DateTime, TimeZone::Utc) => 196.,
        (RowLabel::DateTime, TimeZone::Local) => 240.,
    }
}

fn column_width(channel: &ChannelModel, zone: TimeZone) -> f32 {
    if zone == TimeZone::Local && channel.data_type == Some(DataType::Timestamp) {
        LOCAL_TIME_COLUMN_WIDTH
    } else {
        COLUMN_WIDTH
    }
}

fn empty_state(
    title: &str,
    message: &str,
    action: Option<gpui::Stateful<gpui::Div>>,
    theme: &Theme,
) -> gpui::AnyElement {
    div()
        .flex()
        .flex_col()
        .flex_1()
        .items_center()
        .justify_center()
        .gap(px(8.))
        .child(
            div()
                .text_size(px(18.))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .child(title.to_owned()),
        )
        .child(label(message.to_owned(), theme.muted))
        .children(action.map(|a| a.mt(px(6.))))
        .into_any_element()
}
