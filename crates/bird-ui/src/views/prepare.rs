//! Prepare workflow view and desktop file-reveal/open helpers.

use std::path::{Path, PathBuf};
use std::process::Command;

use gpui::{Context, IntoElement, ParentElement, Styled, div, px};

use crate::app::BirdApp;
use crate::form::FormStatus;
use crate::form::prepare_form::PrepareForm;
use crate::theme::Theme;
use crate::views::controls::{
    action_button, card_title, checkbox_row, field_row, help_note, preview_card, section_header,
    status_banner, stepper_row, warning_banner,
};
use crate::views::finish::{field_error_for, run_disabled_reason};

/// Reminder shown in Prepare mode for downstream darktable editing.
pub const DARKTABLE_DENOISE_REMINDER: &str =
    "Disable darktable's raw denoise and RGB denoise for the resulting .linear.dng.";

/// Copyable CLI command for importing models from the default darktable directory.
pub const IMPORT_MODELS_CLI_COMMAND: &str = "birdproc models import";

/// Derive the read-only `.linear.dng` output path for a CR3 input.
#[must_use]
pub fn derive_prepare_output_path(input: &Path, output_dir: Option<&Path>) -> PathBuf {
    let stem = input.file_stem().unwrap_or_default().to_string_lossy();
    let filename = format!("{stem}.linear.dng");
    output_dir
        .or_else(|| input.parent())
        .map_or_else(|| PathBuf::from(&filename), |dir| dir.join(&filename))
}

/// Format the derived output path display string for the current [`PrepareForm`].
#[must_use]
pub fn derived_prepare_output_display(form: &PrepareForm) -> String {
    let Some(first) = form.inputs.first() else {
        return "<stem>.linear.dng".to_string();
    };
    if form.inputs.len() == 1 {
        return derive_prepare_output_path(first, form.output_dir.as_deref())
            .display()
            .to_string();
    }
    form.output_dir.as_ref().map_or_else(
        || format!("{} CR3 files -> <output_dir>", form.inputs.len()),
        |dir| {
            format!(
                "{} CR3 files -> {}/*.linear.dng",
                form.inputs.len(),
                dir.display()
            )
        },
    )
}

/// Reveal `path` in macOS Finder on a background thread.
///
/// Uses a canonicalized absolute path passed as direct `argv` via
/// [`Command::new`] with no shell invocation.
pub fn reveal_in_finder(path: &Path) {
    let Ok(canonical) = path.canonicalize() else {
        return;
    };
    drop(std::thread::spawn(move || {
        drop(Command::new("open").arg("-R").arg(canonical).status());
    }));
}

/// Open `path` in darktable on a background thread.
///
/// Uses a canonicalized absolute path passed as direct `argv` via
/// [`Command::new`] with no shell invocation.
pub fn open_in_darktable(path: &Path) {
    let Ok(canonical) = path.canonicalize() else {
        return;
    };
    drop(std::thread::spawn(move || {
        drop(
            Command::new("open")
                .arg("-a")
                .arg("darktable")
                .arg(canonical)
                .status(),
        );
    }));
}

/// Render the Prepare workflow central view.
#[allow(clippy::too_many_lines)]
pub fn render_prepare_view(app: &BirdApp, cx: &Context<'_, BirdApp>) -> impl IntoElement {
    let form = app.prepare_form();
    let status = app.prepare_status();
    let show_help = app.show_help();
    let can_run = matches!(status, FormStatus::Valid) && !app.submit_in_flight();
    let disabled_reason = run_disabled_reason(status, app.submit_in_flight());

    let inputs_summary = if form.inputs.is_empty() {
        "No input CR3 selected".to_string()
    } else if form.inputs.len() == 1 {
        form.inputs[0].display().to_string()
    } else {
        format!("{} CR3 files selected", form.inputs.len())
    };

    let mut content = div()
        .flex()
        .flex_col()
        .gap(Theme::GAP_MD)
        .w_full()
        .min_w_0()
        .p(Theme::PANEL_PADDING)
        // Header
        .child(
            div()
                .flex()
                .flex_row()
                .justify_between()
                .items_center()
                .child(section_header("Prepare"))
                .child(
                    div()
                        .text_xs()
                        .text_color(Theme::TEXT_MUTED)
                        .child("Canon EOS R7 full-RAW CR3 → linear DNG"),
                ),
        )
        // Darktable denoise reminder
        .child(warning_banner(&[DARKTABLE_DENOISE_REMINDER.to_string()]))
        // Files card with real picker buttons
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .p(px(12.0))
                .rounded(Theme::RADIUS_MD)
                .border(Theme::BORDER_WIDTH)
                .border_color(Theme::BORDER_SUBTLE)
                .bg(Theme::BG_CARD)
                .child(card_title("Files"))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .gap(Theme::GAP_SM)
                        .child(action_button(
                            "btn-prepare-pick-inputs",
                            "Choose CR3...",
                            true,
                            true,
                            cx.listener(|_app, _e, _w, cx| {
                                BirdApp::choose_prepare_inputs(cx);
                            }),
                        ))
                        .child(action_button(
                            "btn-prepare-pick-outdir",
                            "Choose Output Folder...",
                            true,
                            false,
                            cx.listener(|_app, _e, _w, cx| {
                                BirdApp::choose_prepare_output_dir(cx);
                            }),
                        ))
                        .children((!form.inputs.is_empty()).then(|| {
                            action_button(
                                "btn-prepare-clear-inputs",
                                "Clear",
                                true,
                                false,
                                cx.listener(|app, _e, _w, cx| {
                                    app.clear_prepare_inputs();
                                    cx.notify();
                                }),
                            )
                        })),
                )
                .child(field_row(
                    "Input",
                    inputs_summary,
                    field_error_for(status, "inputs"),
                ))
                .children(show_help.then(|| {
                    help_note("Choose full-resolution Canon EOS R7 .CR3 raw files for Bayer-domain neural denoising before demosaicing.")
                }))
                .child(field_row(
                    "Output (read-only)",
                    derived_prepare_output_display(form),
                    field_error_for(status, "output_dir"),
                ))
                .children(show_help.then(|| {
                    help_note("Auto-derived as <stem>.linear.dng next to the input or in the chosen output folder.")
                })),
        )
        // Settings card
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .p(px(12.0))
                .rounded(Theme::RADIUS_MD)
                .border(Theme::BORDER_WIDTH)
                .border_color(Theme::BORDER_SUBTLE)
                .bg(Theme::BG_CARD)
                .child(card_title("Settings"))
                .child(field_row("Model", "okeinla (bayer_v1)".to_string(), None))
                .children(show_help.then(|| {
                    help_note("Fixed Bayer-domain denoiser (okeinla / bayer_v1) trained for Canon EOS R7 raw sensor noise.")
                }))
                .child(field_row(
                    "Format (read-only)",
                    "linear-dng".to_string(),
                    None,
                ))
                .children(show_help.then(|| {
                    help_note("Uncompressed linear-raw DNG keeps full dynamic range and white-balance freedom for darktable.")
                }))
                .child(field_row(
                    "keep_orientation (read-only)",
                    "true".to_string(),
                    None,
                ))
                .children(show_help.then(|| {
                    help_note("Always true in v1 so EXIF rotation matches your original CR3 when opened in darktable.")
                }))
                .child(stepper_row(
                    "prepare-overlap",
                    "Overlap (sensor px)",
                    form.overlap_text.clone(),
                    field_error_for(status, "overlap"),
                    cx.listener(|app, _e, _w, cx| {
                        app.step_prepare_overlap(-16);
                        cx.notify();
                    }),
                    cx.listener(|app, _e, _w, cx| {
                        app.step_prepare_overlap(16);
                        cx.notify();
                    }),
                ))
                .children(show_help.then(|| {
                    help_note("Sensor-pixel overlap blended between denoise tiles. Higher values avoid tile seams at a modest speed cost.")
                })),
        )
        // Overwrite opt-in
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(checkbox_row(
                    "chk-prepare-overwrite",
                    "Overwrite existing .linear.dng output file",
                    form.overwrite,
                    cx.listener(|app, _e, _w, cx| {
                        app.toggle_prepare_overwrite();
                        cx.notify();
                    }),
                ))
                .children(show_help.then(|| {
                    help_note("Allows replacing an existing .linear.dng at the derived output path. Off by default to protect prior exports.")
                })),
        );

    // Model setup panel when any required model is missing or mismatched
    if app.missing_models_count() > 0 {
        content = content.child(
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .p(px(12.0))
                .rounded(Theme::RADIUS_MD)
                .border(Theme::BORDER_WIDTH)
                .border_color(Theme::WARNING_BORDER)
                .bg(Theme::BG_CARD)
                .child(card_title("Model Setup"))
                .child(div().text_sm().text_color(Theme::TEXT_MUTED).child(format!(
                    "{} required model(s) missing or mismatched.",
                    app.missing_models_count()
                )))
                .child(field_row(
                    "CLI command",
                    IMPORT_MODELS_CLI_COMMAND.to_string(),
                    None,
                ))
                .child(div().flex().flex_row().child(action_button(
                    "btn-import-models",
                    if app.installing_models() {
                        "Importing..."
                    } else {
                        "Import models..."
                    },
                    !app.installing_models(),
                    true,
                    cx.listener(|app, _e, _w, cx| {
                        app.import_models_async(cx);
                        cx.notify();
                    }),
                ))),
        );
    }

    // Status / error banners
    if let Some(err) = app.last_error() {
        content = content.child(status_banner(err, true));
    } else if let Some(notice) = app.last_notice() {
        content = content.child(status_banner(notice, false));
    }

    // Action bar
    content = content.child(
        div()
            .flex()
            .flex_row()
            .flex_wrap()
            .gap(Theme::GAP_SM)
            .items_center()
            .child(action_button(
                "btn-prepare-run",
                if app.submit_in_flight() {
                    "Running..."
                } else {
                    "Run Prepare"
                },
                can_run,
                true,
                cx.listener(|app, _e, _w, cx| {
                    app.submit_prepare();
                    cx.notify();
                }),
            ))
            .child(action_button(
                "btn-prepare-cancel",
                "Cancel",
                app.submit_in_flight(),
                false,
                cx.listener(|app, _e, _w, cx| {
                    app.cancel_active_jobs();
                    cx.notify();
                }),
            ))
            .children(
                disabled_reason
                    .map(|reason| div().text_xs().text_color(Theme::TEXT_MUTED).child(reason)),
            ),
    );

    // Preview card (embedded CR3 JPEG or linear DNG thumbnail)
    let preview_state = app.preview_state_for(app.prepare_preview_path());
    content = content.child(preview_card(
        "RAW / Linear DNG preview",
        preview_state,
        "Choose a .CR3 file to preview",
    ));

    content
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn derive_prepare_output_uses_linear_dng_extension() {
        let input = Path::new("/photos/egret.CR3");
        let out_dir = Path::new("/out");
        assert_eq!(
            derive_prepare_output_path(input, Some(out_dir)),
            PathBuf::from("/out/egret.linear.dng")
        );
        assert_eq!(
            derive_prepare_output_path(input, None),
            PathBuf::from("/photos/egret.linear.dng")
        );
    }

    #[test]
    fn denoise_reminder_and_import_command_are_non_empty() {
        assert!(DARKTABLE_DENOISE_REMINDER.contains("raw denoise"));
        assert!(IMPORT_MODELS_CLI_COMMAND.contains("models import"));
    }
}
