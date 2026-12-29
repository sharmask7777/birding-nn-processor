//! Reusable GPUI control primitives for Birdproc workflow views.

use gpui::{
    ElementId, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement, Styled,
    div,
};

use crate::theme::Theme;

/// Render a compact section heading.
pub fn section_header(title: &'static str) -> impl IntoElement {
    div().text_color(Theme::TEXT_PRIMARY).child(title)
}

/// Render an inline field validation error message.
pub fn field_error_text(message: &str) -> impl IntoElement {
    div()
        .text_color(gpui::rgb(0x00f8_7171))
        .child(message.to_owned())
}

/// Render a labeled read-only or formatted field value with an optional inline error.
pub fn field_row(label: &'static str, value: String, error: Option<&str>) -> impl IntoElement {
    let mut col = div().flex().flex_col().gap(gpui::px(2.0)).child(
        div()
            .flex()
            .flex_row()
            .justify_between()
            .gap(Theme::GAP_SM)
            .px(gpui::px(10.0))
            .py(gpui::px(6.0))
            .rounded(Theme::RADIUS_MD)
            .border(Theme::BORDER_WIDTH)
            .border_color(if error.is_some() {
                gpui::rgb(0x00f8_7171)
            } else {
                Theme::BORDER_SUBTLE
            })
            .bg(Theme::BG_SURFACE)
            .child(div().text_color(Theme::TEXT_MUTED).child(label))
            .child(div().text_color(Theme::TEXT_PRIMARY).child(value)),
    );
    if let Some(msg) = error {
        col = col.child(field_error_text(msg));
    }
    col
}

/// Render a selectable chip button (used for mode, model, format, compression).
pub fn option_chip<F>(
    id: impl Into<ElementId>,
    label: &'static str,
    selected: bool,
    on_click: F,
) -> impl IntoElement
where
    F: Fn(&gpui::ClickEvent, &mut gpui::Window, &mut gpui::App) + 'static,
{
    let (bg, border, text) = if selected {
        (Theme::ACCENT_BG, Theme::ACCENT, Theme::TEXT_PRIMARY)
    } else {
        (Theme::BG_SURFACE, Theme::BORDER_SUBTLE, Theme::TEXT_MUTED)
    };

    div()
        .id(id)
        .px(gpui::px(10.0))
        .py(gpui::px(4.0))
        .rounded(Theme::RADIUS_MD)
        .border(Theme::BORDER_WIDTH)
        .border_color(border)
        .bg(bg)
        .text_color(text)
        .on_click(on_click)
        .child(label)
}

/// Render a checkbox row with a plain consequence label.
pub fn checkbox_row<F>(
    id: impl Into<ElementId>,
    label: &'static str,
    checked: bool,
    on_click: F,
) -> impl IntoElement
where
    F: Fn(&gpui::ClickEvent, &mut gpui::Window, &mut gpui::App) + 'static,
{
    let marker = if checked { "[x]" } else { "[ ]" };
    let border = if checked {
        Theme::ACCENT
    } else {
        Theme::BORDER_SUBTLE
    };

    div()
        .id(id)
        .flex()
        .flex_row()
        .gap(Theme::GAP_SM)
        .items_center()
        .px(gpui::px(8.0))
        .py(gpui::px(6.0))
        .rounded(Theme::RADIUS_MD)
        .border(Theme::BORDER_WIDTH)
        .border_color(border)
        .bg(Theme::BG_SURFACE)
        .on_click(on_click)
        .child(div().text_color(Theme::ACCENT).child(marker))
        .child(div().text_color(Theme::TEXT_PRIMARY).child(label))
}

/// Render a primary or secondary action button.
pub fn action_button<F>(
    id: impl Into<ElementId>,
    label: &'static str,
    enabled: bool,
    primary: bool,
    on_click: F,
) -> impl IntoElement
where
    F: Fn(&gpui::ClickEvent, &mut gpui::Window, &mut gpui::App) + 'static,
{
    let (bg, border, text) = if !enabled {
        (Theme::BG_SURFACE, Theme::BORDER_SUBTLE, Theme::TEXT_MUTED)
    } else if primary {
        (Theme::ACCENT_BG, Theme::ACCENT, Theme::TEXT_PRIMARY)
    } else {
        (Theme::BG_CARD, Theme::BORDER_SUBTLE, Theme::TEXT_PRIMARY)
    };

    let mut el = div()
        .id(id)
        .px(Theme::PANEL_PADDING)
        .py(gpui::px(6.0))
        .rounded(Theme::RADIUS_MD)
        .border(Theme::BORDER_WIDTH)
        .border_color(border)
        .bg(bg)
        .text_color(text)
        .child(label);

    if enabled {
        el = el.on_click(on_click);
    }

    el
}

/// Render a warning banner when one or more warning strings are present.
pub fn warning_banner(warnings: &[String]) -> impl IntoElement {
    let mut box_el = div()
        .flex()
        .flex_col()
        .gap(gpui::px(4.0))
        .p(gpui::px(10.0))
        .rounded(Theme::RADIUS_MD)
        .border(Theme::BORDER_WIDTH)
        .border_color(gpui::rgb(0x00d9_7706))
        .bg(gpui::rgb(0x002c_200d));

    for warning in warnings {
        box_el = box_el.child(
            div()
                .text_color(gpui::rgb(0x00fb_bf24))
                .child(warning.clone()),
        );
    }

    box_el
}
