//! Provenance drawer reading typed `bird_workflow::Sidecar` metadata.

use std::path::Path;

use bird_workflow::Sidecar;
use gpui::{Context, IntoElement, ParentElement, Styled, div, px};

use crate::app::BirdApp;
use crate::theme::Theme;
use crate::views::controls::{action_button, badge, card_title, field_row, warning_banner};

/// Fixed warning displayed whenever a Rescue sidecar is inspected.
pub const RESCUE_FIXED_WARNING: &str =
    "Rescue mode uses a generative model (BSRGAN) that may invent feather detail.";

/// Sanitized provenance summary derived solely from [`bird_workflow::Sidecar`].
///
/// Contains no absolute filesystem paths.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProvenanceSummary {
    /// Workflow name (`"finish"` or `"prepare"`).
    pub workflow: String,
    /// Canonical model ID string.
    pub model_id: String,
    /// Actual execution provider used.
    pub execution_provider: String,
    /// Whether source EXIF/ICC metadata was preserved.
    pub metadata_preserved: bool,
    /// Non-fatal warnings recorded during the run.
    pub warnings: Vec<String>,
    /// Elapsed wall-clock time in milliseconds.
    pub elapsed_ms: u64,
    /// Whether the output is AI-enhanced.
    pub ai_enhanced: bool,
}

impl ProvenanceSummary {
    /// Build a [`ProvenanceSummary`] from a typed [`Sidecar`].
    #[must_use]
    pub fn from_sidecar(sidecar: &Sidecar) -> Self {
        let mut warnings = sidecar.warnings.clone();
        let is_rescue = sidecar.resolved_config.mode == bird_core::Mode::Rescue;
        if is_rescue && !warnings.iter().any(|w| w == RESCUE_FIXED_WARNING) {
            warnings.push(RESCUE_FIXED_WARNING.to_string());
        }
        Self {
            workflow: sidecar.workflow.clone(),
            model_id: sidecar.model.id.clone(),
            execution_provider: sidecar.execution_provider.clone(),
            metadata_preserved: sidecar.metadata_preserved,
            warnings,
            elapsed_ms: sidecar.elapsed_ms,
            ai_enhanced: sidecar.ai_enhanced,
        }
    }
}

/// Read a `.birdproc.json` sidecar via [`Sidecar::read_from`] (never arbitrary JSON).
///
/// # Errors
/// Returns a readable error message if the sidecar cannot be read or parsed.
pub fn load_provenance(path: &Path) -> Result<ProvenanceSummary, String> {
    let sidecar = Sidecar::read_from(path).map_err(|e| e.to_string())?;
    Ok(ProvenanceSummary::from_sidecar(&sidecar))
}

/// Render the provenance drawer when a summary is selected.
pub fn render_provenance_drawer(app: &BirdApp, cx: &Context<'_, BirdApp>) -> impl IntoElement {
    let mut drawer = div()
        .flex()
        .flex_col()
        .gap(px(6.0))
        .p(px(12.0))
        .rounded(Theme::RADIUS_MD)
        .border(Theme::BORDER_WIDTH)
        .border_color(Theme::BORDER_SUBTLE)
        .bg(Theme::BG_CARD)
        .child(
            div()
                .flex()
                .flex_row()
                .justify_between()
                .items_center()
                .child(card_title("Provenance"))
                .child(action_button(
                    "btn-close-provenance",
                    "Close",
                    true,
                    false,
                    cx.listener(|app, _e, _w, cx| {
                        app.clear_provenance();
                        cx.notify();
                    }),
                )),
        );

    if let Some(summary) = app.provenance_summary() {
        drawer = drawer
            .child(field_row("Workflow", summary.workflow.clone(), None))
            .child(field_row("Model", summary.model_id.clone(), None))
            .child(field_row(
                "Execution provider",
                summary.execution_provider.clone(),
                None,
            ))
            .child(field_row(
                "Metadata preserved",
                summary.metadata_preserved.to_string(),
                None,
            ))
            .child(field_row(
                "Elapsed",
                format!("{} ms", summary.elapsed_ms),
                None,
            ));

        if summary.ai_enhanced {
            drawer = drawer.child(div().flex().flex_row().child(badge(
                "AI-enhanced",
                Theme::WARNING_TEXT,
                Theme::WARNING_BG,
            )));
        }

        if !summary.warnings.is_empty() {
            drawer = drawer.child(warning_banner(&summary.warnings));
        }
    }

    drawer
}
