//! Three-pane application shell: left rail, scrollable central work area, and right queue panel.

use bird_models::ExecutionProvider;
use gpui::{
    Context, FontWeight, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, div, px,
};

use crate::app::{ActiveMode, BirdApp};
use crate::theme::Theme;
use crate::views::controls::{action_button, badge, help_note, option_chip};
use crate::views::finish::render_finish_view;
use crate::views::prepare::render_prepare_view;
use crate::views::provenance::render_provenance_drawer;
use crate::views::queue::render_queue_panel;

fn mode_tab(
    label: &'static str,
    subtitle: &'static str,
    target: ActiveMode,
    active: ActiveMode,
    cx: &Context<'_, BirdApp>,
) -> impl IntoElement {
    let is_active = target == active;
    let bg = if is_active {
        Theme::ACCENT_BG
    } else {
        Theme::BG_INPUT
    };
    let title_color = if is_active {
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
        .flex()
        .flex_col()
        .gap(px(2.0))
        .px(px(12.0))
        .py(px(10.0))
        .rounded(Theme::RADIUS_MD)
        .border(Theme::BORDER_WIDTH)
        .border_color(border_color)
        .bg(bg)
        .cursor_pointer()
        .on_click(cx.listener(move |app, _event, _window, cx| {
            app.set_mode(target);
            cx.notify();
        }))
        .child(
            div()
                .text_sm()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(title_color)
                .child(label),
        )
        .child(
            div()
                .text_xs()
                .text_color(Theme::TEXT_MUTED)
                .child(subtitle),
        )
}

/// Render the full three-pane Birdproc shell.
#[allow(clippy::too_many_lines)]
pub fn render_shell(app: &BirdApp, cx: &Context<'_, BirdApp>) -> impl IntoElement {
    let active = app.mode();
    let ep = app.execution_provider();
    let show_help = app.show_help();
    let missing = app.missing_models_count();
    let model_label = format!(
        "{}/{} models",
        app.installed_models_count(),
        app.total_models_count()
    );

    div()
        .flex()
        .flex_row()
        .size_full()
        .min_w_0()
        .min_h_0()
        .bg(Theme::BG_CANVAS)
        .text_color(Theme::TEXT_PRIMARY)
        // Left navigation rail
        .child(
            div()
                .flex()
                .flex_col()
                .justify_between()
                .flex_shrink_0()
                .w(Theme::RAIL_WIDTH)
                .h_full()
                .p(Theme::PANEL_PADDING)
                .bg(Theme::BG_SURFACE)
                .border_r(Theme::BORDER_WIDTH)
                .border_color(Theme::BORDER_SUBTLE)
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(Theme::GAP_SM)
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(2.0))
                                .pb(Theme::GAP_SM)
                                .child(
                                    div()
                                        .text_lg()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(Theme::TEXT_PRIMARY)
                                        .child("Birdproc"),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(Theme::TEXT_MUTED)
                                        .child("darktable companion"),
                                )
                                .child(
                                    div().pt(px(4.0)).child(option_chip(
                                        "toggle-show-help",
                                        if show_help {
                                            "Hide guide"
                                        } else {
                                            "Show guide"
                                        },
                                        show_help,
                                        cx.listener(|app, _e, _w, cx| {
                                            app.toggle_help();
                                            cx.notify();
                                        }),
                                    )),
                                ),
                        )
                        .child(mode_tab(
                            ActiveMode::Prepare.label(),
                            "CR3 → linear DNG",
                            ActiveMode::Prepare,
                            active,
                            cx,
                        ))
                        .children(show_help.then(|| {
                            help_note("Denoise Canon EOS R7 raw CR3 files into linear DNG before darktable editing.")
                        }))
                        .child(mode_tab(
                            ActiveMode::Finish.label(),
                            "TIFF / JPG → upscale",
                            ActiveMode::Finish,
                            active,
                            cx,
                        ))
                        .children(show_help.then(|| {
                            help_note("Upscale and refine finished sRGB TIFF/JPEG exports from darktable.")
                        })),
                )
                // Footer: execution provider & models status
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(Theme::GAP_SM)
                        .pt(Theme::GAP_MD)
                        .border_t(Theme::BORDER_WIDTH)
                        .border_color(Theme::BORDER_SUBTLE)
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(Theme::TEXT_MUTED)
                                .child("Execution Provider"),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .flex_wrap()
                                .gap(px(4.0))
                                .child(option_chip(
                                    "ep-auto",
                                    "Auto",
                                    ep == ExecutionProvider::Auto,
                                    cx.listener(|app, _e, _w, cx| {
                                        app.set_execution_provider(ExecutionProvider::Auto);
                                        cx.notify();
                                    }),
                                ))
                                .child(option_chip(
                                    "ep-coreml",
                                    "CoreML",
                                    ep == ExecutionProvider::CoreMl,
                                    cx.listener(|app, _e, _w, cx| {
                                        app.set_execution_provider(ExecutionProvider::CoreMl);
                                        cx.notify();
                                    }),
                                ))
                                .child(option_chip(
                                    "ep-cpu",
                                    "CPU",
                                    ep == ExecutionProvider::Cpu,
                                    cx.listener(|app, _e, _w, cx| {
                                        app.set_execution_provider(ExecutionProvider::Cpu);
                                        cx.notify();
                                    }),
                                )),
                        )
                        .children(show_help.then(|| {
                            help_note("Auto picks CoreML on Apple Silicon and falls back to CPU. CoreML uses Neural Engine/GPU for speed. CPU is slowest but deterministic.")
                        }))
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .pt(px(4.0))
                                .child(if missing == 0 {
                                    badge(model_label, Theme::SUCCESS, Theme::SUCCESS_BG)
                                } else {
                                    badge(model_label, Theme::WARNING_TEXT, Theme::WARNING_BG)
                                }),
                        )
                        .children((missing > 0).then(|| {
                            action_button(
                                "btn-rail-import-models",
                                if app.installing_models() {
                                    "Importing..."
                                } else {
                                    "Import models"
                                },
                                !app.installing_models(),
                                false,
                                cx.listener(|app, _e, _w, cx| {
                                    app.import_models_async(cx);
                                    cx.notify();
                                }),
                            )
                        })),
                ),
        )
        // Scrollable central work area
        .child(
            div()
                .id("central-scroll")
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .h_full()
                .overflow_y_scroll()
                .child(match active {
                    ActiveMode::Finish => render_finish_view(app, cx).into_any_element(),
                    ActiveMode::Prepare => render_prepare_view(app, cx).into_any_element(),
                })
                .children(app.provenance_summary().map(|_| {
                    div()
                        .px(Theme::PANEL_PADDING)
                        .pb(Theme::PANEL_PADDING)
                        .child(render_provenance_drawer(app, cx))
                })),
        )
        // Right queue panel
        .child(render_queue_panel(app, cx))
}
