//! Three-pane application shell: left rail, central work area, and right queue panel.

use gpui::{
    Context, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement, Styled,
    div,
};

use crate::app::{ActiveMode, BirdApp};
use crate::theme::Theme;
use crate::views::empty::render_empty_state;
use crate::views::finish::render_finish_view;

fn mode_tab(
    label: &'static str,
    target: ActiveMode,
    active: ActiveMode,
    cx: &Context<'_, BirdApp>,
) -> impl IntoElement {
    let is_active = target == active;
    let bg = if is_active {
        Theme::ACCENT_BG
    } else {
        Theme::BG_SURFACE
    };
    let text_color = if is_active {
        Theme::TEXT_PRIMARY
    } else {
        Theme::TEXT_MUTED
    };
    let border_color = if is_active {
        Theme::ACCENT
    } else {
        Theme::BORDER_SUBTLE
    };

    div()
        .id(label)
        .px(Theme::PANEL_PADDING)
        .py(Theme::GAP_SM)
        .rounded(Theme::RADIUS_MD)
        .border(Theme::BORDER_WIDTH)
        .border_color(border_color)
        .bg(bg)
        .text_color(text_color)
        .on_click(cx.listener(move |app, _event, _window, cx| {
            app.set_mode(target);
            cx.notify();
        }))
        .child(label)
}

/// Render the full three-pane Birdproc shell.
pub fn render_shell(app: &BirdApp, cx: &Context<'_, BirdApp>) -> impl IntoElement {
    let active = app.mode();

    div()
        .flex()
        .flex_row()
        .size_full()
        .bg(Theme::BG_CANVAS)
        .text_color(Theme::TEXT_PRIMARY)
        // Left navigation rail
        .child(
            div()
                .flex()
                .flex_col()
                .gap(Theme::GAP_SM)
                .w(Theme::RAIL_WIDTH)
                .h_full()
                .p(Theme::PANEL_PADDING)
                .bg(Theme::BG_SURFACE)
                .border_r(Theme::BORDER_WIDTH)
                .border_color(Theme::BORDER_SUBTLE)
                .child(
                    div()
                        .text_color(Theme::TEXT_PRIMARY)
                        .pb(Theme::GAP_SM)
                        .child("Birdproc"),
                )
                .child(mode_tab(
                    ActiveMode::Prepare.label(),
                    ActiveMode::Prepare,
                    active,
                    cx,
                ))
                .child(mode_tab(
                    ActiveMode::Finish.label(),
                    ActiveMode::Finish,
                    active,
                    cx,
                )),
        )
        // Central work area
        .child(div().flex_1().h_full().child(match active {
            ActiveMode::Finish => render_finish_view(app, cx).into_any_element(),
            ActiveMode::Prepare => render_empty_state(active).into_any_element(),
        }))
        // Right queue panel placeholder
        .child(
            div()
                .flex()
                .flex_col()
                .gap(Theme::GAP_SM)
                .w(Theme::QUEUE_WIDTH)
                .h_full()
                .p(Theme::PANEL_PADDING)
                .bg(Theme::BG_SURFACE)
                .border_l(Theme::BORDER_WIDTH)
                .border_color(Theme::BORDER_SUBTLE)
                .child(div().text_color(Theme::TEXT_PRIMARY).child("Queue"))
                .child(div().text_color(Theme::TEXT_MUTED).child("No jobs queued.")),
        )
}
