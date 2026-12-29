//! Right-hand job queue sidebar view.

use gpui::{
    Context, FontWeight, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, div, px,
};

use crate::app::BirdApp;
use crate::queue::{QueueItem, QueueStatus};
use crate::theme::Theme;
use crate::views::controls::{action_button, card_title};
use crate::views::prepare::{open_in_darktable, reveal_in_finder};

/// Short icon marker for a [`QueueStatus`].
#[must_use]
pub const fn status_icon(status: &QueueStatus) -> &'static str {
    match status {
        QueueStatus::Queued => "○",
        QueueStatus::Running => "◐",
        QueueStatus::Succeeded => "●",
        QueueStatus::OutputSavedSidecarFailed { .. } => "△",
        QueueStatus::Failed(_) => "✕",
        QueueStatus::Cancelled => "⊘",
    }
}

/// Human-readable label for a [`QueueStatus`].
#[must_use]
pub const fn status_label(status: &QueueStatus) -> &'static str {
    match status {
        QueueStatus::Queued => "Queued",
        QueueStatus::Running => "Running",
        QueueStatus::Succeeded => "Succeeded",
        QueueStatus::OutputSavedSidecarFailed { .. } => "Output saved, sidecar failed",
        QueueStatus::Failed(_) => "Failed",
        QueueStatus::Cancelled => "Cancelled — no output written",
    }
}

/// Render a progress ratio text string for a queue item.
#[must_use]
pub fn progress_text(item: &QueueItem) -> Option<String> {
    let stage = item.stage.map(|s| format!("{s:?}"));
    match (stage, item.progress) {
        (Some(s), Some((done, total))) if total > 0 => Some(format!("{s} ({done}/{total})")),
        (Some(s), _) => Some(s),
        (None, Some((done, total))) if total > 0 => Some(format!("{done}/{total}")),
        (None, _) => None,
    }
}

const fn status_color(status: &QueueStatus) -> gpui::Rgba {
    match status {
        QueueStatus::Queued | QueueStatus::Cancelled => Theme::TEXT_MUTED,
        QueueStatus::Running => Theme::ACCENT,
        QueueStatus::Succeeded => Theme::SUCCESS,
        QueueStatus::OutputSavedSidecarFailed { .. } => Theme::WARNING_TEXT,
        QueueStatus::Failed(_) => Theme::ERROR,
    }
}

#[allow(clippy::too_many_lines)]
fn render_queue_item(item: &QueueItem, cx: &Context<'_, BirdApp>) -> impl IntoElement {
    let id = item.id;
    let is_active = matches!(item.status, QueueStatus::Queued | QueueStatus::Running);
    let output_path = item.outcome.as_ref().map(|o| o.output_path.clone());
    let sidecar_path = item.outcome.as_ref().map(|o| o.sidecar_path.clone());
    let accent = status_color(&item.status);

    let mut card = div()
        .flex()
        .flex_col()
        .gap(px(6.0))
        .p(px(10.0))
        .rounded(Theme::RADIUS_MD)
        .border(Theme::BORDER_WIDTH)
        .border_color(Theme::BORDER_SUBTLE)
        .bg(Theme::BG_CARD)
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(Theme::TEXT_PRIMARY)
                        .child(format!("{} {}", status_icon(&item.status), item.title)),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(accent)
                        .child(status_label(&item.status)),
                ),
        );

    if let Some(p_text) = progress_text(item) {
        card = card.child(div().text_xs().text_color(Theme::TEXT_MUTED).child(p_text));
    }

    if let Some((done, total)) = item.progress
        && total > 0
        && is_active
    {
        #[allow(clippy::cast_precision_loss)]
        let frac = (done as f32 / total as f32).clamp(0.0, 1.0);
        card = card.child(
            div()
                .w_full()
                .h(px(4.0))
                .rounded(px(2.0))
                .bg(Theme::BG_INPUT)
                .child(
                    div()
                        .h_full()
                        .w(gpui::relative(frac))
                        .rounded(px(2.0))
                        .bg(Theme::ACCENT),
                ),
        );
    }

    if let QueueStatus::Failed(ref msg) = item.status {
        card = card.child(div().text_xs().text_color(Theme::ERROR).child(msg.clone()));
    }

    if let QueueStatus::OutputSavedSidecarFailed { ref message, .. } = item.status {
        card = card.child(
            div()
                .text_xs()
                .text_color(Theme::WARNING_TEXT)
                .child(message.clone()),
        );
    }

    if is_active {
        card = card.child(div().flex().flex_row().child(action_button(
            format!("btn-cancel-{}", id.0),
            "Cancel",
            true,
            false,
            cx.listener(move |app, _e, _w, cx| {
                app.cancel_job(id);
                cx.notify();
            }),
        )));
    } else if let Some(out) = output_path {
        let out_for_finder = out.clone();
        let out_for_dt = out;
        let mut actions = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .gap(px(4.0))
            .child(action_button(
                format!("btn-reveal-{}", id.0),
                "Finder",
                true,
                false,
                cx.listener(move |_app, _e, _w, _cx| {
                    reveal_in_finder(&out_for_finder);
                }),
            ))
            .child(action_button(
                format!("btn-darktable-{}", id.0),
                "darktable",
                true,
                false,
                cx.listener(move |_app, _e, _w, _cx| {
                    open_in_darktable(&out_for_dt);
                }),
            ));
        if let Some(sc) = sidecar_path {
            actions = actions.child(action_button(
                format!("btn-prov-{}", id.0),
                "Sidecar",
                true,
                false,
                cx.listener(move |_app, _e, _w, cx| {
                    BirdApp::request_provenance(sc.clone(), cx);
                }),
            ));
        }
        card = card.child(actions);
    }

    card
}

/// Render the right-hand queue sidebar panel.
pub fn render_queue_panel(app: &BirdApp, cx: &Context<'_, BirdApp>) -> impl IntoElement {
    let items = app.queue().items();
    let has_finished = items.iter().any(|i| i.status.is_terminal());

    let mut panel = div()
        .id("queue-scroll")
        .flex()
        .flex_col()
        .flex_shrink_0()
        .gap(Theme::GAP_SM)
        .w(Theme::QUEUE_WIDTH)
        .h_full()
        .overflow_y_scroll()
        .p(Theme::PANEL_PADDING)
        .bg(Theme::BG_SURFACE)
        .border_l(Theme::BORDER_WIDTH)
        .border_color(Theme::BORDER_SUBTLE)
        .child(
            div()
                .flex()
                .flex_row()
                .justify_between()
                .items_center()
                .child(card_title("Queue"))
                .child(action_button(
                    "btn-queue-clear",
                    "Clear done",
                    has_finished,
                    false,
                    cx.listener(|app, _e, _w, cx| {
                        app.remove_finished_jobs();
                        cx.notify();
                    }),
                )),
        );

    if items.is_empty() {
        panel = panel.child(
            div()
                .p(px(12.0))
                .rounded(Theme::RADIUS_MD)
                .border(Theme::BORDER_WIDTH)
                .border_color(Theme::BORDER_SUBTLE)
                .bg(Theme::BG_INPUT)
                .text_sm()
                .text_color(Theme::TEXT_MUTED)
                .child("No jobs queued yet."),
        );
    } else {
        for item in items {
            panel = panel.child(render_queue_item(item, cx));
        }
    }

    panel
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    #[test]
    fn cancelled_and_sidecar_failed_labels_are_distinct() {
        assert_eq!(
            status_label(&QueueStatus::Cancelled),
            "Cancelled — no output written"
        );
        let sidecar_err = QueueStatus::OutputSavedSidecarFailed {
            output_path: PathBuf::from("out.tif"),
            message: "permission denied".into(),
        };
        assert_eq!(status_label(&sidecar_err), "Output saved, sidecar failed");
        assert_ne!(
            status_icon(&sidecar_err),
            status_icon(&QueueStatus::Failed("x".into()))
        );
    }
}
