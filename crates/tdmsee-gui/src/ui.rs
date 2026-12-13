//! Small building blocks shared by the views.

use gpui::{div, prelude::*, px, Div, ElementId, Hsla, SharedString, Stateful};

use crate::icons::{icon, Icon};
use crate::theme::Theme;

/// A push button. Attach `on_click` only when enabled (see [`enabled`]).
pub fn button(id: impl Into<ElementId>, theme: &Theme) -> Stateful<Div> {
    let hover = theme.hover;
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .gap(px(5.))
        .h(px(24.))
        .px(px(9.))
        .rounded(px(5.))
        .bg(theme.control)
        .text_size(px(12.))
        .text_color(theme.text)
        .cursor_pointer()
        .hover(move |s| s.bg(hover))
}

/// A borderless button holding only an icon.
pub fn icon_button(id: impl Into<ElementId>, kind: Icon, theme: &Theme) -> Stateful<Div> {
    let hover = theme.hover;
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(24.))
        .rounded(px(5.))
        .cursor_pointer()
        .hover(move |s| s.bg(hover))
        .child(icon(kind, theme.text, 14.))
}

/// Greys out a control that cannot be used right now.
pub fn enabled<E: Styled>(element: E, enabled: bool) -> E {
    if enabled {
        element
    } else {
        element.opacity(0.4)
    }
}

pub fn label(text: impl Into<SharedString>, color: Hsla) -> Div {
    div()
        .flex_none()
        .text_size(px(12.))
        .text_color(color)
        .child(text.into())
}

/// One row of a popup menu.
pub fn menu_item(
    id: impl Into<ElementId>,
    text: impl Into<SharedString>,
    checked: bool,
    theme: &Theme,
) -> Stateful<Div> {
    let accent = theme.accent;
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(6.))
        .px(px(10.))
        .py(px(4.))
        .rounded(px(4.))
        .text_size(px(13.))
        .text_color(theme.text)
        .cursor_pointer()
        .hover(move |s| s.bg(accent).text_color(gpui::white()))
        .child(div().w(px(12.)).child(if checked { "✓" } else { "" }))
        .child(text.into())
}

pub fn menu_panel(theme: &Theme) -> Div {
    div()
        .flex()
        .flex_col()
        .min_w(px(160.))
        .p(px(4.))
        .rounded(px(7.))
        .border_1()
        .border_color(theme.border)
        .bg(theme.background)
        .shadow_lg()
}

pub fn divider(theme: &Theme) -> Div {
    div().h(px(1.)).w_full().flex_none().bg(theme.border)
}

/// A label/value row as in the inspector: label on the left, value right-aligned.
pub fn detail_row(
    label: impl Into<SharedString>,
    value: impl Into<SharedString>,
    theme: &Theme,
) -> Div {
    div()
        .flex()
        .justify_between()
        .items_start()
        .gap(px(8.))
        .text_size(px(11.))
        .child(
            div()
                .flex_none()
                .max_w(px(150.))
                .text_color(theme.muted)
                .child(label.into()),
        )
        .child(
            div()
                .min_w_0()
                .text_color(theme.text)
                .text_right()
                .child(value.into()),
        )
}

/// A segmented control: a row of mutually exclusive options.
pub fn segmented(theme: &Theme) -> Div {
    div()
        .flex()
        .flex_none()
        .gap(px(2.))
        .p(px(2.))
        .rounded(px(6.))
        .bg(theme.control)
}

/// One option of a [`segmented`] control; the active one is raised.
pub fn segment(id: impl Into<ElementId>, active: bool, theme: &Theme) -> Stateful<Div> {
    let (bg, fg) = if active {
        (theme.background, theme.text)
    } else {
        (theme.control, theme.muted)
    };
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(5.))
        .px(px(10.))
        .h(px(20.))
        .rounded(px(4.))
        .text_size(px(12.))
        .bg(bg)
        .text_color(fg)
        .when(active, |el| el.shadow_sm())
        .cursor_pointer()
}

/// A shortcut for `action`, active everywhere or only in a key `context`. Unlike
/// `KeyBinding::new`, which panics on it, this understands `secondary-`: Command on
/// macOS and Control elsewhere.
pub fn key_binding(
    keys: &str,
    action: impl gpui::Action,
    context: Option<&str>,
    cx: &gpui::App,
) -> gpui::KeyBinding {
    let context = context.map(|context| {
        gpui::KeyBindingContextPredicate::parse(context)
            .expect("invalid key context")
            .into()
    });
    gpui::KeyBinding::load(keys, Box::new(action), context, false, None, cx)
        .expect("invalid shortcut")
}
