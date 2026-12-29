//! Finish workflow view and pure form/warning/request helpers.

use std::path::PathBuf;

use bird_core::{Mode, OutputFormat, TiffCompression, UpscaleModel};
use bird_workflow::{FinishOverrides, FinishRequest, JobRequest, derive_finish_output_path};
use gpui::{Context, IntoElement, ParentElement, Styled, div};

use crate::app::BirdApp;
use crate::form::finish_form::FinishForm;
use crate::form::{FieldError, FormStatus};
use crate::theme::Theme;
use crate::views::controls::{
    action_button, checkbox_row, field_row, option_chip, section_header, warning_banner,
};

/// Darktable export guidance shown when no input TIFF is selected.
pub const DARKTABLE_EXPORT_REMINDER: &str = "16-bit sRGB TIFF, no alpha, baked orientation";

/// Switch the Finish form's [`Mode`], auto-pairing the matching default model
/// (`RealPlkSrX2` for Faithful, `BsrGanX2` for Rescue) while keeping
/// `allow_generative` unchecked.
pub const fn apply_mode_selection(form: &mut FinishForm, mode: Mode) {
    form.mode = mode;
    form.model = match mode {
        Mode::Faithful => UpscaleModel::RealPlkSrX2,
        Mode::Rescue => UpscaleModel::BsrGanX2,
    };
    form.allow_generative = false;
    form.mark_dirty();
}

/// Compute user-facing warning strings for the current [`FinishForm`] state.
///
/// Includes `"generative"` for Rescue / generative models and `"4x"` for 4× models.
#[must_use]
pub fn finish_warnings(form: &FinishForm) -> Vec<String> {
    let mut warnings = Vec::new();
    let is_generative = form.mode == Mode::Rescue
        || matches!(form.model, UpscaleModel::BsrGanX2 | UpscaleModel::BsrGanX4);
    if is_generative {
        warnings.push(
            "Rescue mode uses a generative model (BSRGAN) that may invent feather detail."
                .to_string(),
        );
    }
    if matches!(
        form.model,
        UpscaleModel::RealPlkSrX4 | UpscaleModel::BsrGanX4
    ) {
        warnings.push(
            "4x upscaling produces very large outputs and requires a small crop.".to_string(),
        );
    }
    if form.inputs.iter().any(|p| {
        p.extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("jpg") || e.eq_ignore_ascii_case("jpeg"))
    }) {
        warnings.push(
            "lossy 8-bit JPEG source; upscaling may amplify compression artefacts".to_string(),
        );
    }
    warnings
}

/// Find the inline validation error message for a given field name.
#[must_use]
pub fn field_error_for<'a>(status: &'a FormStatus, field: &str) -> Option<&'a str> {
    match status {
        FormStatus::Invalid(errors) => errors
            .iter()
            .find(|e| e.field == field)
            .map(|e| e.message.as_str()),
        FormStatus::Valid | FormStatus::NeedsSetup(_) => None,
    }
}

/// Label for the output preview pane.
///
/// Returns `"previous settings"` when the form has been edited since the last
/// successful Finish result.
#[must_use]
pub const fn output_preview_label(form: &FinishForm, has_result: bool) -> &'static str {
    if has_result && form.is_dirty() {
        "Output preview (previous settings)"
    } else if has_result {
        "Output preview"
    } else {
        "No output preview yet"
    }
}

/// Build validated [`JobRequest::Finish`] items from the current form.
///
/// Returns `Err` (and yields no job requests) when the form is invalid or
/// missing required paths.
///
/// # Errors
/// Returns the validation [`FieldError`] list when the form cannot be submitted.
#[cfg_attr(not(test), allow(dead_code))]
pub fn build_finish_requests(form: &FinishForm) -> Result<Vec<JobRequest>, Vec<FieldError>> {
    match form.form_status() {
        FormStatus::Valid => {}
        FormStatus::Invalid(errors) => return Err(errors),
        FormStatus::NeedsSetup(msg) => return Err(vec![FieldError::new("inputs", msg)]),
    }

    let (config, policy) = form.validate_fields()?;
    let mut requests = Vec::with_capacity(form.inputs.len());

    for input in &form.inputs {
        let (output, output_dir) = if form.inputs.len() == 1 {
            form.output.as_ref().map_or_else(
                || {
                    let dir = form
                        .output_dir
                        .clone()
                        .or_else(|| input.parent().map(PathBuf::from))
                        .unwrap_or_else(|| PathBuf::from("."));
                    (None, Some(dir))
                },
                |explicit| (Some(explicit.clone()), None),
            )
        } else if let Some(ref dir) = form.output_dir {
            (None, Some(dir.clone()))
        } else {
            return Err(vec![FieldError::new(
                "output_dir",
                "Select an output directory for batch Finish",
            )]);
        };

        let overrides = FinishOverrides {
            mode: Some(config.mode),
            model: Some(config.upscale_model),
            overlap: Some(config.overlap),
            detail_amount: Some(config.detail.amount),
            detail_radius_centipx: Some(config.detail.radius_centipx),
            detail_threshold: Some(config.detail.threshold),
            crop: config.crop,
            mask_strength: config.mask.map(|m| m.strength),
            mask_feather: config.mask.map(|m| m.feather_centipx),
            format: Some(config.output.format),
            compression: Some(config.output.compression),
            jpeg_quality: config.output.jpeg_quality,
        };

        requests.push(JobRequest::Finish(FinishRequest {
            input: input.clone(),
            output,
            output_dir,
            preset_ref: None,
            preset_file: None,
            overrides,
            mask: form.mask_path.clone(),
            policy,
            execution_provider: form.ep,
            model_dir: None,
        }));
    }

    Ok(requests)
}

fn derived_output_display(form: &FinishForm) -> String {
    let Some(first) = form.inputs.first() else {
        return "—".to_string();
    };
    if form.inputs.len() == 1 {
        if let Some(ref explicit) = form.output {
            return explicit.display().to_string();
        }
        let dir = form
            .output_dir
            .clone()
            .or_else(|| first.parent().map(PathBuf::from))
            .unwrap_or_else(|| PathBuf::from("."));
        return derive_finish_output_path(first, &dir, form.model, form.format)
            .display()
            .to_string();
    }
    form.output_dir.as_ref().map_or_else(
        || format!("{} inputs (choose output dir)", form.inputs.len()),
        |dir| format!("{} files -> {}", form.inputs.len(), dir.display()),
    )
}

/// Render the Finish workflow central view.
#[allow(clippy::too_many_lines)]
pub fn render_finish_view(app: &BirdApp, cx: &Context<'_, BirdApp>) -> impl IntoElement {
    let form = app.finish_form();
    let status = app.finish_status();
    let warnings = finish_warnings(form);
    let can_run = matches!(status, FormStatus::Valid) && !app.submit_in_flight();

    let inputs_summary = if form.inputs.is_empty() {
        "No input TIFF selected".to_string()
    } else if form.inputs.len() == 1 {
        form.inputs[0].display().to_string()
    } else {
        format!("{} TIFF files selected", form.inputs.len())
    };

    let mask_disabled_note = if form.detail_amount_text.trim() == "0" {
        " (inactive when detail amount = 0)"
    } else {
        ""
    };

    let mut content = div()
        .flex()
        .flex_col()
        .gap(Theme::GAP_SM)
        .size_full()
        .p(Theme::PANEL_PADDING)
        // Header
        .child(
            div()
                .flex()
                .flex_row()
                .justify_between()
                .items_center()
                .child(section_header("Finish"))
                .child(
                    div()
                        .text_color(Theme::TEXT_MUTED)
                        .child(if form.inputs.is_empty() {
                            DARKTABLE_EXPORT_REMINDER
                        } else {
                            "Ready to validate"
                        }),
                ),
        )
        // Inputs & derived output
        .child(
            div()
                .flex()
                .flex_col()
                .gap(gpui::px(6.0))
                .p(gpui::px(12.0))
                .rounded(Theme::RADIUS_MD)
                .border(Theme::BORDER_WIDTH)
                .border_color(Theme::BORDER_SUBTLE)
                .bg(Theme::BG_CARD)
                .child(field_row(
                    "Input",
                    inputs_summary,
                    field_error_for(status, "inputs"),
                ))
                .child(field_row(
                    "Output",
                    derived_output_display(form),
                    field_error_for(status, "output")
                        .or_else(|| field_error_for(status, "output_dir")),
                )),
        )
        // Mode & model selectors
        .child(
            div()
                .flex()
                .flex_row()
                .gap(Theme::GAP_SM)
                .items_center()
                .child(div().text_color(Theme::TEXT_MUTED).child("Mode:"))
                .child(option_chip(
                    "mode-faithful",
                    "Faithful",
                    form.mode == Mode::Faithful,
                    cx.listener(|app, _e, _w, cx| {
                        app.set_finish_mode(Mode::Faithful);
                        cx.notify();
                    }),
                ))
                .child(option_chip(
                    "mode-rescue",
                    "Rescue",
                    form.mode == Mode::Rescue,
                    cx.listener(|app, _e, _w, cx| {
                        app.set_finish_mode(Mode::Rescue);
                        cx.notify();
                    }),
                )),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .gap(Theme::GAP_SM)
                .items_center()
                .child(div().text_color(Theme::TEXT_MUTED).child("Model:"))
                .child(option_chip(
                    "model-realplksr-x2",
                    "RealPlkSR 2x",
                    form.model == UpscaleModel::RealPlkSrX2,
                    cx.listener(|app, _e, _w, cx| {
                        app.set_finish_model(UpscaleModel::RealPlkSrX2);
                        cx.notify();
                    }),
                ))
                .child(option_chip(
                    "model-realplksr-x4",
                    "RealPlkSR 4x",
                    form.model == UpscaleModel::RealPlkSrX4,
                    cx.listener(|app, _e, _w, cx| {
                        app.set_finish_model(UpscaleModel::RealPlkSrX4);
                        cx.notify();
                    }),
                ))
                .child(option_chip(
                    "model-bsrgan-x2",
                    "BSRGAN 2x",
                    form.model == UpscaleModel::BsrGanX2,
                    cx.listener(|app, _e, _w, cx| {
                        app.set_finish_model(UpscaleModel::BsrGanX2);
                        cx.notify();
                    }),
                ))
                .child(option_chip(
                    "model-bsrgan-x4",
                    "BSRGAN 4x",
                    form.model == UpscaleModel::BsrGanX4,
                    cx.listener(|app, _e, _w, cx| {
                        app.set_finish_model(UpscaleModel::BsrGanX4);
                        cx.notify();
                    }),
                )),
        )
        // Format & compression
        .child(
            div()
                .flex()
                .flex_row()
                .gap(Theme::GAP_SM)
                .items_center()
                .child(div().text_color(Theme::TEXT_MUTED).child("Format:"))
                .child(option_chip(
                    "fmt-tiff16",
                    "TIFF-16",
                    form.format == OutputFormat::Tiff16,
                    cx.listener(|app, _e, _w, cx| {
                        app.set_finish_format(OutputFormat::Tiff16);
                        cx.notify();
                    }),
                ))
                .child(option_chip(
                    "fmt-jpeg",
                    "JPEG",
                    form.format == OutputFormat::Jpeg,
                    cx.listener(|app, _e, _w, cx| {
                        app.set_finish_format(OutputFormat::Jpeg);
                        cx.notify();
                    }),
                ))
                .child(div().text_color(Theme::TEXT_MUTED).child("Compression:"))
                .child(option_chip(
                    "cmp-none",
                    "None",
                    form.compression == TiffCompression::None,
                    cx.listener(|app, _e, _w, cx| {
                        app.set_finish_compression(TiffCompression::None);
                        cx.notify();
                    }),
                ))
                .child(option_chip(
                    "cmp-deflate",
                    "Deflate",
                    form.compression == TiffCompression::Deflate,
                    cx.listener(|app, _e, _w, cx| {
                        app.set_finish_compression(TiffCompression::Deflate);
                        cx.notify();
                    }),
                )),
        )
        // Parameters grid
        .child(
            div()
                .flex()
                .flex_col()
                .gap(gpui::px(6.0))
                .p(gpui::px(12.0))
                .rounded(Theme::RADIUS_MD)
                .border(Theme::BORDER_WIDTH)
                .border_color(Theme::BORDER_SUBTLE)
                .bg(Theme::BG_CARD)
                .child(field_row(
                    "Overlap (px)",
                    form.overlap_text.clone(),
                    field_error_for(status, "overlap"),
                ))
                .child(field_row(
                    "Detail amount",
                    form.detail_amount_text.clone(),
                    field_error_for(status, "detail_amount"),
                ))
                .child(field_row(
                    "Detail radius (px)",
                    format!("{} px", form.detail_radius_text),
                    field_error_for(status, "detail_radius"),
                ))
                .child(field_row(
                    "Detail threshold",
                    form.detail_threshold_text.clone(),
                    field_error_for(status, "detail_threshold"),
                ))
                .child(field_row(
                    "Mask feather (px)",
                    format!("{} px{mask_disabled_note}", form.mask_feather_text),
                    field_error_for(status, "mask_feather"),
                )),
        );

    // Collapsible Advanced section (crop)
    content = content.child(
        div()
            .flex()
            .flex_col()
            .gap(gpui::px(6.0))
            .child(option_chip(
                "toggle-advanced",
                if app.advanced_open() {
                    "Hide Advanced"
                } else {
                    "Advanced (crop)"
                },
                app.advanced_open(),
                cx.listener(|app, _e, _w, cx| {
                    app.toggle_advanced();
                    cx.notify();
                }),
            )),
    );

    if app.advanced_open() {
        content = content.child(field_row(
            "Crop (x,y,w,h)",
            if form.crop_text.is_empty() {
                "Full frame".to_string()
            } else {
                form.crop_text.clone()
            },
            field_error_for(status, "crop"),
        ));
    }

    // Opt-in safety checkboxes
    content = content
        .child(checkbox_row(
            "chk-allow-generative",
            "Rescue: allow generative upscaling that may invent feather detail",
            form.allow_generative,
            cx.listener(|app, _e, _w, cx| {
                app.toggle_allow_generative();
                cx.notify();
            }),
        ))
        .child(checkbox_row(
            "chk-allow-4x",
            "4x: allow 4x output (requires a small crop)",
            form.allow_4x,
            cx.listener(|app, _e, _w, cx| {
                app.toggle_allow_4x();
                cx.notify();
            }),
        ))
        .child(checkbox_row(
            "chk-overwrite",
            "Overwrite existing output file",
            form.overwrite,
            cx.listener(|app, _e, _w, cx| {
                app.toggle_overwrite();
                cx.notify();
            }),
        ));

    // Warning banner
    if !warnings.is_empty() {
        content = content.child(warning_banner(&warnings));
    }

    // Action bar
    content = content.child(
        div()
            .flex()
            .flex_row()
            .gap(Theme::GAP_SM)
            .items_center()
            .child(action_button(
                "btn-finish-run",
                "Run",
                can_run,
                true,
                cx.listener(|_app, _e, _w, cx| {
                    cx.notify();
                }),
            ))
            .child(action_button(
                "btn-finish-cancel",
                "Cancel",
                app.submit_in_flight(),
                false,
                cx.listener(|_app, _e, _w, cx| {
                    cx.notify();
                }),
            )),
    );

    // Side-by-side preview header
    let output_label = output_preview_label(form, app.has_finish_result());
    content = content.child(
        div()
            .flex()
            .flex_row()
            .gap(Theme::GAP_SM)
            .flex_1()
            .child(
                div()
                    .flex_1()
                    .p(gpui::px(12.0))
                    .rounded(Theme::RADIUS_MD)
                    .border(Theme::BORDER_WIDTH)
                    .border_color(Theme::BORDER_SUBTLE)
                    .bg(Theme::BG_SURFACE)
                    .child(div().text_color(Theme::TEXT_MUTED).child("Input preview")),
            )
            .child(
                div()
                    .flex_1()
                    .p(gpui::px(12.0))
                    .rounded(Theme::RADIUS_MD)
                    .border(Theme::BORDER_WIDTH)
                    .border_color(Theme::BORDER_SUBTLE)
                    .bg(Theme::BG_SURFACE)
                    .child(div().text_color(Theme::TEXT_MUTED).child(output_label)),
            ),
    );

    content
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_form_yields_no_job_request() {
        let mut form = FinishForm::default();
        form.inputs = vec![PathBuf::from("/tmp/bird.tif")];
        apply_mode_selection(&mut form, Mode::Rescue);
        // allow_generative remains false, so Rescue is invalid
        assert!(!form.allow_generative);
        assert!(build_finish_requests(&form).is_err());
    }

    #[test]
    fn warnings_include_generative_and_4x() {
        let mut form = FinishForm::default();
        assert_eq!(finish_warnings(&form), Vec::<String>::new());

        apply_mode_selection(&mut form, Mode::Rescue);
        let rescue_warnings = finish_warnings(&form);
        assert!(
            rescue_warnings
                .iter()
                .any(|w| w.to_ascii_lowercase().contains("generative"))
        );

        form.model = UpscaleModel::BsrGanX4;
        let four_x_warnings = finish_warnings(&form);
        assert!(
            four_x_warnings
                .iter()
                .any(|w| w.to_ascii_lowercase().contains("4x"))
        );
    }

    #[test]
    fn mode_selection_auto_pairs_default_model_and_clears_generative_opt_in() {
        let mut form = FinishForm::default();
        form.allow_generative = true;

        apply_mode_selection(&mut form, Mode::Rescue);
        assert_eq!(form.mode, Mode::Rescue);
        assert_eq!(form.model, UpscaleModel::BsrGanX2);
        assert!(!form.allow_generative);

        apply_mode_selection(&mut form, Mode::Faithful);
        assert_eq!(form.mode, Mode::Faithful);
        assert_eq!(form.model, UpscaleModel::RealPlkSrX2);
        assert!(!form.allow_generative);
    }

    #[test]
    fn output_preview_label_marks_previous_settings_when_dirty_after_result() {
        let mut form = FinishForm::default();
        assert_eq!(output_preview_label(&form, false), "No output preview yet");
        form.mark_result_shown();
        assert_eq!(output_preview_label(&form, true), "Output preview");
        form.mark_dirty();
        assert_eq!(
            output_preview_label(&form, true),
            "Output preview (previous settings)"
        );
    }

    #[test]
    fn valid_form_builds_finish_job_request() {
        let mut form = FinishForm::default();
        form.inputs = vec![PathBuf::from("/tmp/bird.tif")];
        form.output_dir = Some(PathBuf::from("/tmp/out"));
        let requests = build_finish_requests(&form).unwrap();
        assert_eq!(requests.len(), 1);
    }
}
