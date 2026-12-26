//! The inspector: file properties, and per selected channel its metadata,
//! statistics over the loaded window, and stored properties.

use gpui::{div, prelude::*, px, Context, IntoElement};
use tdms::format::fixed;

use crate::app::AppView;
use crate::icons::{icon, Icon};
use crate::theme::Theme;
use crate::ui::{detail_row, divider, label};

impl AppView {
    pub fn render_inspector(&mut self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let zone = self.settings.time_zone;
        let mut body = div().flex().flex_col().gap(px(10.)).p(px(12.));
        match self.file() {
            None => {
                body = body.child(
                    div()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(px(6.))
                        .pt(px(40.))
                        .child(
                            div()
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .child("No File Loaded"),
                        )
                        .child(label("Open a TDMS file to inspect metadata.", theme.muted)),
                );
            }
            Some(file) => {
                if !file.properties.is_empty() {
                    let open = self.show_file_properties;
                    body = body.child(
                        disclosure("file-props", "File Properties", open, theme).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.show_file_properties = !this.show_file_properties;
                                cx.notify();
                            }),
                        ),
                    );
                    if open {
                        body =
                            body.children(file.properties.iter().map(|p| {
                                detail_row(p.name.clone(), p.text(zone).into_owned(), theme)
                            }));
                    }
                    body = body.child(divider(theme));
                }

                let open = self.show_channel_metadata;
                body = body.child(
                    disclosure("channel-meta", "Channel Metadata", open, theme).on_click(
                        cx.listener(|this, _, _, cx| {
                            this.show_channel_metadata = !this.show_channel_metadata;
                            cx.notify();
                        }),
                    ),
                );
                if open {
                    let channels = self.state.filtered_selected_channels();
                    if channels.is_empty() {
                        body = body.child(label(
                            "No selected channels match the current filter.",
                            theme.muted,
                        ));
                    }
                    for c in channels {
                        let mut block = div()
                            .flex()
                            .flex_col()
                            .gap(px(4.))
                            .py(px(6.))
                            .child(
                                div()
                                    .text_size(px(13.))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .child(c.name.clone()),
                            )
                            .children(c.description.clone().map(|d| label(d, theme.muted)));
                        if let Some(unit) = &c.unit {
                            block = block.child(detail_row("Unit", unit.clone(), theme));
                        }
                        block = block
                            .child(detail_row("Data Type", c.type_name(), theme))
                            .child(detail_row(
                                "Samples",
                                if c.data_count_is_estimated {
                                    format!("~{} (still indexing)", c.data_count)
                                } else {
                                    c.data_count.to_string()
                                },
                                theme,
                            ));
                        if let Some(rate) = c.sample_rate {
                            block = block.child(detail_row(
                                "Sample Rate",
                                format!("{rate:.2} Hz"),
                                theme,
                            ));
                        }
                        // Computed over the loaded read window, not the whole channel.
                        if let Some(s) = self.state.statistics(c) {
                            block = block
                                .child(divider(theme).my(px(2.)))
                                .child(detail_row("Min", fixed(s.min, 4), theme))
                                .child(detail_row("Max", fixed(s.max, 4), theme))
                                .child(detail_row("Mean", fixed(s.mean, 4), theme))
                                .child(detail_row("Std Dev", fixed(s.std_dev, 4), theme));
                        }
                        if !c.properties.is_empty() {
                            block = block.child(divider(theme).my(px(2.))).children(
                                c.properties.iter().map(|p| {
                                    detail_row(p.name.clone(), p.text(zone).into_owned(), theme)
                                }),
                            );
                        }
                        body = body.child(block);
                    }
                }
            }
        }
        div()
            .id("inspector")
            .flex_none()
            .w(px(270.))
            .h_full()
            .bg(theme.panel)
            .overflow_y_scroll()
            .child(body)
    }
}

fn disclosure(
    id: &'static str,
    title: &'static str,
    open: bool,
    theme: &Theme,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(6.))
        .cursor_pointer()
        .child(icon(
            if open {
                Icon::ChevronDown
            } else {
                Icon::ChevronRight
            },
            theme.muted,
            10.,
        ))
        .child(
            div()
                .text_size(px(13.))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .child(title),
        )
}
