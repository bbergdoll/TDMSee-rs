//! A plain text tooltip view.

use gpui::{div, prelude::*, px, Context, Window};

use crate::theme::Theme;

pub struct Tooltip(pub String);

impl Render for Tooltip {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = *cx.global::<Theme>();
        div()
            .px(px(8.))
            .py(px(4.))
            .rounded(px(5.))
            .border_1()
            .border_color(theme.border)
            .bg(theme.background)
            .text_color(theme.text)
            .text_size(px(12.))
            .shadow_md()
            .child(self.0.clone())
    }
}
