//! Empty-state placeholder panel for the central work area.

use gpui::{IntoElement, ParentElement, Styled, div};

use crate::app::ActiveMode;
use crate::theme::Theme;

/// Render the central empty-state panel for the active workflow mode.
pub fn render_empty_state(mode: ActiveMode) -> impl IntoElement {
    let (heading, body) = match mode {
        ActiveMode::Prepare => (
            "Prepare RAW Files",
            "Drop a Canon .CR3 file or choose an input to denoise into a linear DNG for darktable.",
        ),
        ActiveMode::Finish => (
            "Finish Exports",
            "Drop a 16-bit TIFF or JPEG export to upscale and refine feather detail.",
        ),
    };

    div()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .size_full()
        .p(Theme::PANEL_PADDING)
        .child(
            div()
                .flex()
                .flex_col()
                .gap(Theme::GAP_SM)
                .p(Theme::PANEL_PADDING)
                .bg(Theme::BG_CARD)
                .border(Theme::BORDER_WIDTH)
                .border_color(Theme::BORDER_SUBTLE)
                .rounded(Theme::RADIUS_MD)
                .max_w(gpui::px(420.0))
                .child(div().text_color(Theme::TEXT_PRIMARY).child(heading))
                .child(div().text_color(Theme::TEXT_MUTED).child(body)),
        )
}
