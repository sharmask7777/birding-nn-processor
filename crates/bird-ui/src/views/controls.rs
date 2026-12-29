//! Reusable GPUI control primitives for Birdproc workflow views.

use gpui::{
    ElementId, FontWeight, InteractiveElement, IntoElement, ObjectFit, ParentElement, Rgba,
    StatefulInteractiveElement, Styled, StyledImage, div, img, px,
};

use crate::preview::PreviewState;
use crate::theme::Theme;

/// Render a section heading.
pub fn section_header(title: &'static str) -> impl IntoElement {
    div()
        .text_lg()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(Theme::TEXT_PRIMARY)
        .child(title)
}

/// Render a small card subheading.
pub fn card_title(title: &'static str) -> impl IntoElement {
    div()
        .text_sm()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(Theme::TEXT_PRIMARY)
        .child(title)
}

/// Render a compact muted educational guide note beneath a control.
pub fn help_note(text: &str) -> impl IntoElement {
    div()
        .text_xs()
        .text_color(Theme::TEXT_MUTED)
        .pt(px(1.0))
        .pb(px(2.0))
        .child(text.to_owned())
}

/// Render a compact status pill badge.
pub fn badge(label: impl Into<gpui::SharedString>, fg: Rgba, bg: Rgba) -> impl IntoElement {
    div()
        .px(px(8.0))
        .py(px(2.0))
        .rounded(Theme::RADIUS_SM)
        .bg(bg)
        .border(Theme::BORDER_WIDTH)
        .border_color(fg)
        .text_xs()
        .font_weight(FontWeight::MEDIUM)
        .text_color(fg)
        .child(label.into())
}

/// Render an inline field validation error message.
pub fn field_error_text(message: &str) -> impl IntoElement {
    div()
        .text_xs()
        .text_color(Theme::ERROR)
        .child(message.to_owned())
}

/// Render a labeled read-only or formatted field value with an optional inline error.
pub fn field_row(label: &'static str, value: String, error: Option<&str>) -> impl IntoElement {
    let mut col = div().flex().flex_col().gap(px(2.0)).min_w_0().child(
        div()
            .flex()
            .flex_row()
            .justify_between()
            .items_center()
            .gap(Theme::GAP_SM)
            .px(px(10.0))
            .py(px(6.0))
            .min_w_0()
            .rounded(Theme::RADIUS_SM)
            .border(Theme::BORDER_WIDTH)
            .border_color(if error.is_some() {
                Theme::ERROR
            } else {
                Theme::BORDER_SUBTLE
            })
            .bg(Theme::BG_INPUT)
            .child(
                div()
                    .text_sm()
                    .text_color(Theme::TEXT_MUTED)
                    .flex_shrink_0()
                    .child(label),
            )
            .child(
                div()
                    .text_sm()
                    .text_color(Theme::TEXT_PRIMARY)
                    .min_w_0()
                    .child(value),
            ),
    );
    if let Some(msg) = error {
        col = col.child(field_error_text(msg));
    }
    col
}

/// Render a labeled numeric parameter row with `-` and `+` stepper buttons.
pub fn stepper_row<F1, F2>(
    id_prefix: &'static str,
    label: &'static str,
    value: String,
    error: Option<&str>,
    on_dec: F1,
    on_inc: F2,
) -> impl IntoElement
where
    F1: Fn(&gpui::ClickEvent, &mut gpui::Window, &mut gpui::App) + 'static,
    F2: Fn(&gpui::ClickEvent, &mut gpui::Window, &mut gpui::App) + 'static,
{
    let mut col = div().flex().flex_col().gap(px(2.0)).min_w_0().child(
        div()
            .flex()
            .flex_row()
            .justify_between()
            .items_center()
            .gap(Theme::GAP_SM)
            .px(px(10.0))
            .py(px(5.0))
            .rounded(Theme::RADIUS_SM)
            .border(Theme::BORDER_WIDTH)
            .border_color(if error.is_some() {
                Theme::ERROR
            } else {
                Theme::BORDER_SUBTLE
            })
            .bg(Theme::BG_INPUT)
            .child(div().text_sm().text_color(Theme::TEXT_MUTED).child(label))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(6.0))
                    .child(small_button(format!("{id_prefix}-dec"), "-", on_dec))
                    .child(
                        div()
                            .min_w(px(68.0))
                            .flex()
                            .justify_center()
                            .text_sm()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(Theme::TEXT_PRIMARY)
                            .child(value),
                    )
                    .child(small_button(format!("{id_prefix}-inc"), "+", on_inc)),
            ),
    );
    if let Some(msg) = error {
        col = col.child(field_error_text(msg));
    }
    col
}

fn small_button<F>(id: impl Into<ElementId>, label: &'static str, on_click: F) -> impl IntoElement
where
    F: Fn(&gpui::ClickEvent, &mut gpui::Window, &mut gpui::App) + 'static,
{
    div()
        .id(id)
        .w(px(26.0))
        .h(px(24.0))
        .flex()
        .items_center()
        .justify_center()
        .rounded(Theme::RADIUS_SM)
        .border(Theme::BORDER_WIDTH)
        .border_color(Theme::BORDER_SUBTLE)
        .bg(Theme::BG_CARD)
        .text_sm()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(Theme::TEXT_PRIMARY)
        .cursor_pointer()
        .on_click(on_click)
        .child(label)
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
        (Theme::BG_INPUT, Theme::BORDER_SUBTLE, Theme::TEXT_MUTED)
    };

    div()
        .id(id)
        .px(px(10.0))
        .py(px(5.0))
        .rounded(Theme::RADIUS_SM)
        .border(Theme::BORDER_WIDTH)
        .border_color(border)
        .bg(bg)
        .text_sm()
        .text_color(text)
        .cursor_pointer()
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
    let marker = if checked { "✓" } else { "" };
    let border = if checked {
        Theme::ACCENT
    } else {
        Theme::BORDER_SUBTLE
    };
    let box_bg = if checked {
        Theme::ACCENT_BG
    } else {
        Theme::BG_INPUT
    };

    div()
        .id(id)
        .flex()
        .flex_row()
        .gap(Theme::GAP_SM)
        .items_center()
        .px(px(10.0))
        .py(px(7.0))
        .rounded(Theme::RADIUS_SM)
        .border(Theme::BORDER_WIDTH)
        .border_color(border)
        .bg(Theme::BG_INPUT)
        .cursor_pointer()
        .on_click(on_click)
        .child(
            div()
                .w(px(18.0))
                .h(px(18.0))
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(4.0))
                .border(Theme::BORDER_WIDTH)
                .border_color(border)
                .bg(box_bg)
                .text_xs()
                .font_weight(FontWeight::BOLD)
                .text_color(Theme::TEXT_PRIMARY)
                .child(marker),
        )
        .child(div().text_sm().text_color(Theme::TEXT_PRIMARY).child(label))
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
        .px(px(12.0))
        .py(px(6.0))
        .rounded(Theme::RADIUS_SM)
        .border(Theme::BORDER_WIDTH)
        .border_color(border)
        .bg(bg)
        .text_sm()
        .font_weight(if primary {
            FontWeight::SEMIBOLD
        } else {
            FontWeight::NORMAL
        })
        .text_color(text)
        .flex_shrink_0()
        .child(label);

    if enabled {
        el = el.cursor_pointer().on_click(on_click);
    }

    el
}

/// Render a warning banner when one or more warning strings are present.
pub fn warning_banner(warnings: &[String]) -> impl IntoElement {
    let mut box_el = div()
        .flex()
        .flex_col()
        .gap(px(4.0))
        .p(px(10.0))
        .rounded(Theme::RADIUS_SM)
        .border(Theme::BORDER_WIDTH)
        .border_color(Theme::WARNING_BORDER)
        .bg(Theme::WARNING_BG);

    for warning in warnings {
        box_el = box_el.child(
            div()
                .text_sm()
                .text_color(Theme::WARNING_TEXT)
                .child(warning.clone()),
        );
    }

    box_el
}

/// Render a compact error or notice banner.
pub fn status_banner(message: &str, is_error: bool) -> impl IntoElement {
    let (border, bg, text) = if is_error {
        (Theme::ERROR, Theme::ERROR_BG, Theme::ERROR)
    } else {
        (Theme::SUCCESS, Theme::SUCCESS_BG, Theme::SUCCESS)
    };
    div()
        .p(px(10.0))
        .rounded(Theme::RADIUS_SM)
        .border(Theme::BORDER_WIDTH)
        .border_color(border)
        .bg(bg)
        .text_sm()
        .text_color(text)
        .child(message.to_owned())
}

/// Render a single image preview card backed by [`PreviewState`].
pub fn preview_card(
    title: impl Into<gpui::SharedString>,
    state: Option<&PreviewState>,
    empty_hint: &'static str,
) -> impl IntoElement {
    let body = match state {
        None => div()
            .flex()
            .items_center()
            .justify_center()
            .size_full()
            .text_sm()
            .text_color(Theme::TEXT_MUTED)
            .child(empty_hint)
            .into_any_element(),
        Some(PreviewState::Loading) => div()
            .flex()
            .items_center()
            .justify_center()
            .size_full()
            .text_sm()
            .text_color(Theme::TEXT_MUTED)
            .child("Loading preview...")
            .into_any_element(),
        Some(PreviewState::Ready(image)) => img(image.clone())
            .size_full()
            .object_fit(ObjectFit::Contain)
            .into_any_element(),
        Some(PreviewState::Failed(err)) => div()
            .flex()
            .items_center()
            .justify_center()
            .size_full()
            .p(px(12.0))
            .text_sm()
            .text_color(Theme::ERROR)
            .child(format!("Preview unavailable: {err}"))
            .into_any_element(),
        Some(PreviewState::UnsupportedRawCard { filename, note }) => div()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(4.0))
            .size_full()
            .p(px(12.0))
            .child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(Theme::TEXT_PRIMARY)
                    .child(filename.clone()),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(Theme::TEXT_MUTED)
                    .child(note.clone()),
            )
            .into_any_element(),
    };

    div()
        .flex()
        .flex_col()
        .gap(px(6.0))
        .flex_1()
        .min_w_0()
        .h(px(260.0))
        .p(px(10.0))
        .rounded(Theme::RADIUS_MD)
        .border(Theme::BORDER_WIDTH)
        .border_color(Theme::BORDER_SUBTLE)
        .bg(Theme::BG_SURFACE)
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(Theme::TEXT_MUTED)
                .child(title.into()),
        )
        .child(
            div()
                .flex_1()
                .min_h_0()
                .w_full()
                .overflow_hidden()
                .rounded(Theme::RADIUS_SM)
                .bg(Theme::BG_CANVAS)
                .child(body),
        )
}
