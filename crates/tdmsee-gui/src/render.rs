//! The window layout: toolbar, sidebar, detail, inspector, plus popups and modals.

use gpui::{
    anchored, deferred, div, prelude::*, px, Context, ExternalPaths, IntoElement, MouseButton,
    Render, Window,
};
use tdms::format::byte_count;
use tdms::TimeZone;

use crate::app::*;
use crate::icons::{icon, Icon};
use crate::settings::{ChartStyle, ChartTool, RowLabel, ZoomMode};
use crate::state::{RowTimes, ViewMode, SIZE_PRESETS};
use crate::theme::Theme;
use crate::ui::{
    button, divider, enabled, icon_button, label, menu_item, menu_panel, segment, segmented,
};

impl Render for AppView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Self::theme(cx);
        let title = match self.file() {
            Some(f) => format!("{} — TDMSee", f.display_name),
            None => "TDMSee".to_owned(),
        };
        if title != self.window_title {
            window.set_window_title(&title);
            self.window_title = title;
        }
        // Set when the app has to draw the window's frame itself (see window_frame).
        let frame = crate::window_frame::client_decorations(window);

        div()
            .id("root")
            .key_context("TDMSee")
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(|this, _: &Open, _, cx| this.prompt_open(cx)))
            .on_action(cx.listener(|this, _: &ExportCsv, _, cx| this.export_csv(cx)))
            .on_action(
                cx.listener(|this, action: &OpenRecent, _, cx| this.open_recent(action.index, cx)),
            )
            .on_action(cx.listener(|this, _: &ClearRecent, _, cx| this.clear_recent(cx)))
            .on_action(cx.listener(|this, _: &ApplyWindow, _, cx| this.commit_window_fields(cx)))
            .on_action(cx.listener(|this, _: &PreviousWindow, _, cx| {
                if this.state.can_navigate_back() && !this.loading.active {
                    this.state.navigate_back();
                    this.window_changed(cx);
                }
            }))
            .on_action(cx.listener(|this, _: &NextWindow, _, cx| {
                if this.state.can_navigate_forward() && !this.loading.active {
                    this.state.navigate_forward();
                    this.window_changed(cx);
                }
            }))
            .on_action(cx.listener(|this, _: &JumpToStart, _, cx| {
                if this.state.jump_to_start() {
                    this.window_changed(cx);
                }
            }))
            .on_action(cx.listener(|this, _: &JumpToEnd, _, cx| {
                if this.state.jump_to_end() {
                    this.window_changed(cx);
                }
            }))
            .on_action(cx.listener(|this, _: &ZoomIn, _, cx| this.zoom(ZoomAction::In, cx)))
            .on_action(cx.listener(|this, _: &ZoomOut, _, cx| this.zoom(ZoomAction::Out, cx)))
            .on_action(cx.listener(|this, _: &ResetZoom, _, cx| this.zoom(ZoomAction::Reset, cx)))
            .on_action(cx.listener(|this, _: &UndoZoom, _, cx| this.undo_zoom(false, cx)))
            .on_action(cx.listener(|this, _: &RedoZoom, _, cx| this.undo_zoom(true, cx)))
            .on_action(cx.listener(|this, _: &ToggleCursor, _, cx| this.toggle_cursor(cx)))
            .on_action(cx.listener(|this, _: &ToggleInspector, _, cx| this.toggle_inspector(cx)))
            .on_action(cx.listener(|this, _: &ShowTable, _, cx| {
                this.state.set_view_mode(ViewMode::Table);
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &ShowGraph, _, cx| {
                this.state.set_view_mode(ViewMode::Graph);
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &ChartStyleLine, _, cx| {
                this.set_chart_style(ChartStyle::Line, cx)
            }))
            .on_action(cx.listener(|this, _: &ChartStylePoints, _, cx| {
                this.set_chart_style(ChartStyle::Points, cx)
            }))
            .on_action(cx.listener(|this, _: &ChartStyleLineAndPoints, _, cx| {
                this.set_chart_style(ChartStyle::LineAndPoints, cx)
            }))
            .on_action(
                cx.listener(|this, _: &ZoomTool, _, cx| this.set_chart_tool(ChartTool::Zoom, cx)),
            )
            .on_action(
                cx.listener(|this, _: &PanTool, _, cx| this.set_chart_tool(ChartTool::Pan, cx)),
            )
            .on_action(cx.listener(|this, _: &ZoomModeXOnly, _, cx| {
                this.set_zoom_mode(ZoomMode::XAxisOnly, cx)
            }))
            .on_action(
                cx.listener(|this, _: &ZoomModeXAndY, _, cx| {
                    this.set_zoom_mode(ZoomMode::XAndY, cx)
                }),
            )
            .on_action(
                cx.listener(|this, _: &TimeZoneUtc, _, cx| this.set_time_zone(TimeZone::Utc, cx)),
            )
            .on_action(
                cx.listener(|this, _: &TimeZoneLocal, _, cx| {
                    this.set_time_zone(TimeZone::Local, cx)
                }),
            )
            .on_action(
                cx.listener(|this, _: &RowLabelIndex, _, cx| {
                    this.set_row_label(RowLabel::Index, cx)
                }),
            )
            .on_action(cx.listener(|this, _: &RowLabelElapsedTime, _, cx| {
                this.set_row_label(RowLabel::ElapsedTime, cx)
            }))
            .on_action(cx.listener(|this, _: &RowLabelDateTime, _, cx| {
                this.set_row_label(RowLabel::DateTime, cx)
            }))
            .on_action(cx.listener(|this, _: &AddTab, _, cx| {
                if this.file().is_some() {
                    this.state.add_tab();
                    cx.notify();
                }
            }))
            .on_action(cx.listener(|this, _: &About, _, cx| this.show_about(cx)))
            .on_action(cx.listener(|_, _: &Help, _, cx| {
                cx.open_url(&format!("{REPOSITORY_URL}#using-tdmsee"))
            }))
            .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| {
                if let Some(path) = paths.paths().first() {
                    this.open_file(path.clone(), cx);
                }
            }))
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.background)
            .text_color(theme.text)
            .text_size(px(13.))
            .when_some(frame, |el, tiling| {
                el.when(!tiling.is_tiled(), |el| {
                    el.border_1().border_color(theme.border)
                })
                .child(crate::window_frame::title_bar(
                    &self.window_title,
                    self.title_bar_drag.clone(),
                    window,
                    &theme,
                ))
                .child(divider(&theme))
            })
            .child(self.render_toolbar(&theme, cx))
            .child(divider(&theme))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .child(self.render_sidebar(&theme, cx))
                    .child(div().w(px(1.)).h_full().bg(theme.border))
                    .child(self.render_detail(&theme, window, cx))
                    .when(self.settings.inspector_shown, |el| {
                        el.child(div().w(px(1.)).h_full().bg(theme.border))
                            .child(self.render_inspector(&theme, cx))
                    }),
            )
            .children(self.render_popup(&theme, cx))
            .children(self.render_modal(&theme, cx))
            .when_some(frame, |el, tiling| {
                el.child(crate::window_frame::resize_edges(tiling))
            })
    }
}

impl AppView {
    fn render_toolbar(&mut self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let has_file = self.file().is_some();
        let view_mode = self.state.view_mode();
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.))
            .h(px(52.))
            .px(px(12.))
            .bg(theme.toolbar)
            .child(
                button("open", theme)
                    .child(icon(Icon::Folder, theme.text, 14.))
                    .child("Open")
                    .on_click(cx.listener(|this, _, _, cx| this.prompt_open(cx))),
            )
            .child(
                enabled(
                    button("recent", theme),
                    !self.settings.recent_files.is_empty(),
                )
                .child("Recent")
                .child(icon(Icon::ChevronDown, theme.muted, 10.))
                .when(!self.settings.recent_files.is_empty(), |el| {
                    el.on_click(cx.listener(|this, event: &gpui::ClickEvent, _, cx| {
                        this.toggle_popup(Popup::Recent, event.position(), cx)
                    }))
                }),
            )
            .when(has_file, |el| {
                el.child(
                    button("export", theme)
                        .child(icon(Icon::Export, theme.text, 14.))
                        .child("Export CSV")
                        .on_click(cx.listener(|this, _, _, cx| this.export_csv(cx))),
                )
            })
            .child(self.render_file_info(theme))
            .child(div().flex_1())
            .when(has_file, |el| {
                el.child(
                    button("time-zone", theme)
                        .child(self.settings.time_zone.label())
                        .child(icon(Icon::ChevronDown, theme.muted, 10.))
                        .tooltip(|_, cx| {
                            cx.new(|_| {
                                crate::ui_tooltip::Tooltip("Time zone for timestamps".into())
                            })
                            .into()
                        })
                        .on_click(cx.listener(|this, event: &gpui::ClickEvent, _, cx| {
                            this.toggle_popup(Popup::TimeZone, event.position(), cx)
                        })),
                )
                .child(
                    segmented(theme)
                        .child(
                            segment("table", view_mode == ViewMode::Table, theme)
                                .px(px(14.))
                                .child("Table")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.state.set_view_mode(ViewMode::Table);
                                    cx.notify();
                                })),
                        )
                        .child(
                            segment("graph", view_mode == ViewMode::Graph, theme)
                                .px(px(14.))
                                .child("Graph")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.state.set_view_mode(ViewMode::Graph);
                                    cx.notify();
                                })),
                        ),
                )
            })
            .child(
                icon_button("inspector", Icon::Sidebar, theme)
                    .when(self.settings.inspector_shown, |el| el.bg(theme.control))
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_inspector(cx))),
            )
            .when(has_file, |el| {
                el.child(div().w(px(260.)).child(self.filter_input.clone()))
            })
            .when(!cfg!(target_os = "macos"), |el| {
                // The menu bar is native only on macOS; elsewhere About lives here.
                el.child(
                    button("about", theme)
                        .child("?")
                        .on_click(cx.listener(|this, _, _, cx| this.show_about(cx))),
                )
            })
    }

    fn render_file_info(&self, theme: &Theme) -> impl IntoElement {
        let loading = &self.loading;
        let mut info = div()
            .flex()
            .items_center()
            .gap(px(20.))
            .px(px(12.))
            .min_w_0();
        if let Some(file) = self.file() {
            info = info.child(
                div()
                    .flex()
                    .flex_col()
                    .min_w_0()
                    .child(
                        div()
                            .text_size(px(15.))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .truncate()
                            .child(file.display_name.clone()),
                    )
                    .child(
                        label(
                            format!(
                                "{} • {} groups • {} channels",
                                byte_count(file.size_bytes),
                                file.groups.len(),
                                file.channel_count()
                            ),
                            theme.muted,
                        )
                        .truncate(),
                    ),
            );
        }
        if loading.indicator || (self.file().is_none() && loading.active) {
            let progress = loading.progress().clamp(0.0, 1.0) as f32;
            info = info.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .when(!loading.status.is_empty(), |el| {
                        el.child(label(loading.status.clone(), theme.muted))
                    })
                    .child(
                        div()
                            .w(px(200.))
                            .h(px(4.))
                            .rounded(px(2.))
                            .bg(theme.control)
                            .child(
                                div()
                                    .h_full()
                                    .rounded(px(2.))
                                    .bg(theme.accent)
                                    .w(px(200. * progress.max(0.02))),
                            ),
                    ),
            );
        }
        info
    }

    pub fn toggle_popup(
        &mut self,
        popup: Popup,
        position: gpui::Point<gpui::Pixels>,
        cx: &mut Context<Self>,
    ) {
        self.popup = match self.popup {
            Some((open, _)) if open == popup => None,
            _ => Some((popup, position)),
        };
        cx.notify();
    }

    fn render_popup(&mut self, theme: &Theme, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let (popup, position) = self.popup?;
        let mut panel = menu_panel(theme);
        match popup {
            Popup::SizePresets => {
                for preset in SIZE_PRESETS {
                    panel = panel.child(
                        menu_item(
                            ("preset", preset),
                            tdms::format::grouped(preset as u64),
                            self.state.read_count == preset,
                            theme,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.popup = None;
                            if this.state.set_point_count(preset) {
                                this.window_changed(cx);
                            }
                            cx.notify();
                        })),
                    );
                }
                let total = self.state.max_selected_samples();
                panel = panel.child(divider(theme)).child(
                    enabled(
                        menu_item("preset-all", "All samples", false, theme),
                        total > 0,
                    )
                    .when(total > 0, |el| {
                        el.on_click(cx.listener(move |this, _, _, cx| {
                            this.popup = None;
                            if this.state.set_point_count(total.max(1)) {
                                this.window_changed(cx);
                            }
                            cx.notify();
                        }))
                    }),
                );
            }
            Popup::ChartStyle => {
                for style in ChartStyle::ALL {
                    panel = panel.child(
                        menu_item(
                            style.label(),
                            style.label(),
                            self.settings.chart_style == style,
                            theme,
                        )
                        .on_click(
                            cx.listener(move |this, _, _, cx| this.set_chart_style(style, cx)),
                        ),
                    );
                }
            }
            Popup::ZoomMode => {
                for mode in [ZoomMode::XAxisOnly, ZoomMode::XAndY] {
                    panel = panel.child(
                        menu_item(
                            mode.label(),
                            mode.label(),
                            self.settings.zoom_mode == mode,
                            theme,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| this.set_zoom_mode(mode, cx))),
                    );
                }
            }
            Popup::TimeZone => {
                for zone in TimeZone::ALL {
                    panel = panel.child(
                        menu_item(
                            zone.label(),
                            zone.label(),
                            self.settings.time_zone == zone,
                            theme,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| this.set_time_zone(zone, cx))),
                    );
                }
            }
            Popup::RowLabel => {
                let channels = self.state.filtered_selected_channels();
                let resolve = |label| RowTimes::resolve(label, &channels);
                let shown = resolve(self.settings.row_label).map_or(RowLabel::Index, |r| r.kind());
                for row_label in RowLabel::ALL {
                    let available = resolve(row_label).is_some();
                    panel =
                        panel.child(
                            enabled(
                                menu_item(
                                    row_label.label(),
                                    row_label.label(),
                                    shown == row_label,
                                    theme,
                                ),
                                available,
                            )
                            .when(available, |el| {
                                el.on_click(cx.listener(move |this, _, _, cx| {
                                    this.set_row_label(row_label, cx)
                                }))
                            }),
                        );
                }
                let missing = if resolve(RowLabel::ElapsedTime).is_none() {
                    Some("Times need channels with the same sample rate.")
                } else if resolve(RowLabel::DateTime).is_none() {
                    Some("Dates need channels with the same start time.")
                } else {
                    None
                };
                panel = panel
                    .children(missing.map(|text| label(text, theme.muted).px(px(10.)).py(px(4.))));
            }
            Popup::Recent => {
                for (index, path) in self.settings.recent_files.iter().enumerate() {
                    let name = path
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    panel = panel.child(
                        menu_item(("recent", index), name, false, theme)
                            .tooltip({
                                let full = path.display().to_string();
                                move |_, cx| {
                                    cx.new(|_| crate::ui_tooltip::Tooltip(full.clone())).into()
                                }
                            })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.popup = None;
                                this.open_recent(index, cx);
                            })),
                    );
                }
                panel = panel.child(divider(theme)).child(
                    menu_item("recent-clear", "Clear Menu", false, theme).on_click(cx.listener(
                        |this, _, _, cx| {
                            this.popup = None;
                            this.clear_recent(cx);
                        },
                    )),
                );
            }
            Popup::TabMenu(id) => {
                panel = panel.child(
                    menu_item("rename-tab", "Rename Tab", false, theme).on_click(cx.listener(
                        move |this, _, window, cx| {
                            this.popup = None;
                            this.start_rename(id, window, cx);
                        },
                    )),
                );
            }
        }
        Some(deferred(
            anchored().position(position).snap_to_window().child(
                panel
                    .id("popup")
                    .occlude()
                    .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                        this.popup = None;
                        cx.notify();
                    })),
            ),
        ))
    }

    fn render_modal(&mut self, theme: &Theme, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let modal = self.modal.as_ref()?;
        Some(deferred(
            div()
                .id("modal-backdrop")
                .occlude()
                .absolute()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .bg(gpui::hsla(0., 0., 0., 0.3))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(10.))
                        .w(px(380.))
                        .p(px(20.))
                        .rounded(px(10.))
                        .bg(theme.background)
                        .border_1()
                        .border_color(theme.border)
                        .shadow_lg()
                        .child(
                            div()
                                .text_size(px(15.))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .child(modal.title.clone()),
                        )
                        .child(div().text_size(px(13.)).child(modal.message.clone()))
                        .children(modal.detail.clone().map(|d| label(d, theme.muted)))
                        .child(
                            div()
                                .flex()
                                .justify_end()
                                .gap(px(8.))
                                .children(modal.link.map(|url| {
                                    button("modal-link", theme)
                                        .child("Project Page")
                                        .on_click(move |_, _, cx| cx.open_url(url))
                                }))
                                .child(
                                    button("modal-ok", theme)
                                        .bg(theme.accent)
                                        .text_color(gpui::white())
                                        .px(px(18.))
                                        .child("OK")
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.modal = None;
                                            cx.notify();
                                        })),
                                ),
                        ),
                ),
        ))
    }
}
