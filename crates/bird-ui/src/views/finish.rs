//! Finish workflow view and pure form/warning/request helpers.

use std::path::PathBuf;

use bird_core::{Mode, OutputFormat, TiffCompression, UpscaleModel};
use bird_workflow::{FinishOverrides, FinishRequest, JobRequest, derive_finish_output_path};
use gpui::{
    Context, FontWeight, IntoElement, ObjectFit, ParentElement, Styled, StyledImage, div, img, px,
};

use crate::app::{BirdApp, PreviewLayout};
use crate::form::finish_form::{
    CropPreset, FinishForm, MaskMode, crop_output_summary, crop_step_for, parse_crop_rect_opt,
};
use crate::form::{FieldError, FormStatus};
use crate::theme::Theme;
use crate::views::controls::{
    action_button, card_title, checkbox_row, field_row, help_note, option_chip, preview_card,
    section_header, status_banner, stepper_row, warning_banner,
};

/// Darktable export guidance shown when no input TIFF is selected.
pub const DARKTABLE_EXPORT_REMINDER: &str = "16-bit sRGB TIFF or JPEG, no alpha, baked orientation";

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

/// Short reason explaining why the Run button is disabled, if applicable.
#[must_use]
pub fn run_disabled_reason(status: &FormStatus, submit_in_flight: bool) -> Option<String> {
    if submit_in_flight {
        return Some("Job running...".to_string());
    }
    match status {
        FormStatus::Valid => None,
        FormStatus::NeedsSetup(msg) => Some(msg.clone()),
        FormStatus::Invalid(errors) => errors.first().map(|e| e.message.clone()),
    }
}

/// Build validated [`JobRequest::Finish`] items from the current form.
///
/// # Errors
/// Returns the validation [`FieldError`] list when the form cannot be submitted.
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

        let (mask_feather, mask_path) = match form.mask_mode {
            MaskMode::AutoCenter => (Some(0), None),
            MaskMode::WholeImage | MaskMode::External => (
                config.mask.map(|m| m.feather_centipx),
                form.mask_path.clone(),
            ),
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
            mask_feather,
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
            mask: mask_path,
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
    let show_help = app.show_help();
    let warnings = finish_warnings(form);
    let can_run = matches!(status, FormStatus::Valid) && !app.submit_in_flight();
    let disabled_reason = run_disabled_reason(status, app.submit_in_flight());
    let dims = app.finish_input_dims();
    let active_crop = parse_crop_rect_opt(&form.crop_text);
    let crop_step = dims.map_or(50, crop_step_for);
    let crop_summary = crop_output_summary(dims, active_crop, form.model.scale());
    let selected_preset = app.crop_preset();

    let inputs_summary = if form.inputs.is_empty() {
        "No input file selected".to_string()
    } else if form.inputs.len() == 1 {
        form.inputs[0].display().to_string()
    } else {
        format!("{} files selected", form.inputs.len())
    };

    let mask_summary = form.mask_path.as_ref().map_or_else(
        || "None (whole image)".to_string(),
        |p| p.display().to_string(),
    );

    let mask_inactive_note = if form.detail_amount_text.trim() == "0" {
        " (inactive: detail amount = 0)"
    } else {
        ""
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
                .flex_wrap()
                .justify_between()
                .items_center()
                .gap(Theme::GAP_SM)
                .child(section_header("Finish"))
                .child(div().text_xs().text_color(Theme::TEXT_MUTED).child(
                    if form.inputs.is_empty() {
                        DARKTABLE_EXPORT_REMINDER
                    } else {
                        "AI-enhanced post-darktable upscale"
                    },
                )),
        )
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
                            "btn-finish-pick-inputs",
                            "Choose TIFF / JPEG...",
                            true,
                            true,
                            cx.listener(|_app, _e, _w, cx| {
                                BirdApp::choose_finish_inputs(cx);
                            }),
                        ))
                        .child(action_button(
                            "btn-finish-pick-outdir",
                            "Choose Output Folder...",
                            true,
                            false,
                            cx.listener(|_app, _e, _w, cx| {
                                BirdApp::choose_finish_output_dir(cx);
                            }),
                        ))
                        .children((!form.inputs.is_empty()).then(|| {
                            action_button(
                                "btn-finish-clear-inputs",
                                "Clear",
                                true,
                                false,
                                cx.listener(|app, _e, _w, cx| {
                                    app.clear_finish_inputs();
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
                    help_note("Pick 16-bit sRGB TIFF or JPEG exports from darktable (no alpha, baked orientation). TIFF-16 keeps full precision; JPEG is lossy 8-bit.")
                }))
                .child(field_row(
                    "Output",
                    derived_output_display(form),
                    field_error_for(status, "output")
                        .or_else(|| field_error_for(status, "output_dir")),
                ))
                .children(show_help.then(|| {
                    help_note("Auto-named alongside your input or inside the chosen folder. Never overwrites existing files unless enabled below.")
                })),
        )
        // Model & Output card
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
                .child(card_title("Model & Format"))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .gap(Theme::GAP_SM)
                        .items_center()
                        .child(
                            div()
                                .w(px(84.0))
                                .text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(Theme::TEXT_MUTED)
                                .child("Mode"),
                        )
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
                .children(show_help.then(|| {
                    help_note("Faithful preserves real feather texture strictly. Rescue allows generative detail reconstruction (BSRGAN) for soft or heavily cropped shots.")
                }))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .gap(Theme::GAP_SM)
                        .items_center()
                        .child(
                            div()
                                .w(px(84.0))
                                .text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(Theme::TEXT_MUTED)
                                .child("Model"),
                        )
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
                .children(show_help.then(|| {
                    help_note("RealPLKSR is faithful; BSRGAN is generative. 2x gives 4× total pixels (recommended). 4x gives 16× total pixels—use a crop first to limit RAM and disk use.")
                }))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .gap(Theme::GAP_SM)
                        .items_center()
                        .child(
                            div()
                                .w(px(84.0))
                                .text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(Theme::TEXT_MUTED)
                                .child("Format"),
                        )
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
                        .child(
                            div()
                                .pl(px(10.0))
                                .text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(Theme::TEXT_MUTED)
                                .child("Compression"),
                        )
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
                .children(show_help.then(|| {
                    help_note("Format: TIFF-16 keeps 16-bit depth for further grading in darktable; JPEG writes small 8-bit files for sharing. Compression: None is fastest/largest; Deflate is lossless ZIP for TIFF-16 only.")
                })),
        )
        // Interactive Parameters card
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
                .child(card_title("Detail & Tiling"))
                .child(stepper_row(
                    "overlap",
                    "Overlap (px)",
                    form.overlap_text.clone(),
                    field_error_for(status, "overlap"),
                    cx.listener(|app, _e, _w, cx| {
                        app.step_finish_overlap(-8);
                        cx.notify();
                    }),
                    cx.listener(|app, _e, _w, cx| {
                        app.step_finish_overlap(8);
                        cx.notify();
                    }),
                ))
                .children(show_help.then(|| {
                    help_note("Pixel overlap blended between inference tiles. Higher values reduce tile seams at a modest speed cost.")
                }))
                .child(stepper_row(
                    "detail-amount",
                    "Detail amount",
                    form.detail_amount_text.clone(),
                    field_error_for(status, "detail_amount"),
                    cx.listener(|app, _e, _w, cx| {
                        app.step_detail_amount(-5);
                        cx.notify();
                    }),
                    cx.listener(|app, _e, _w, cx| {
                        app.step_detail_amount(5);
                        cx.notify();
                    }),
                ))
                .children(show_help.then(|| {
                    help_note("Strength of subtle post-upscale micro-contrast/sharpening (0 disables sharpening completely).")
                }))
                .child(stepper_row(
                    "detail-radius",
                    "Detail radius (px)",
                    format!("{} px", form.detail_radius_text),
                    field_error_for(status, "detail_radius"),
                    cx.listener(|app, _e, _w, cx| {
                        app.step_detail_radius(-10);
                        cx.notify();
                    }),
                    cx.listener(|app, _e, _w, cx| {
                        app.step_detail_radius(10);
                        cx.notify();
                    }),
                ))
                .children(show_help.then(|| {
                    help_note("Edge width for sharpening. Lower (0.5–0.8 px) targets fine feather barbs; higher enhances broader transitions.")
                }))
                .child(stepper_row(
                    "detail-threshold",
                    "Detail threshold",
                    form.detail_threshold_text.clone(),
                    field_error_for(status, "detail_threshold"),
                    cx.listener(|app, _e, _w, cx| {
                        app.step_detail_threshold(-1);
                        cx.notify();
                    }),
                    cx.listener(|app, _e, _w, cx| {
                        app.step_detail_threshold(1);
                        cx.notify();
                    }),
                ))
                .children(show_help.then(|| {
                    help_note("Ignores tiny brightness changes below this threshold so sensor grain and smooth sky stay clean.")
                })),
        )
        // Subject Mask card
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
                .child(card_title("Subject Mask"))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .gap(Theme::GAP_SM)
                        .items_center()
                        .child(option_chip(
                            "mask-mode-whole",
                            "Whole image",
                            form.mask_mode == MaskMode::WholeImage,
                            cx.listener(|app, _e, _w, cx| {
                                app.set_mask_mode(MaskMode::WholeImage);
                                cx.notify();
                            }),
                        ))
                        .child(option_chip(
                            "mask-mode-auto",
                            "Auto center",
                            form.mask_mode == MaskMode::AutoCenter,
                            cx.listener(|app, _e, _w, cx| {
                                app.set_mask_mode(MaskMode::AutoCenter);
                                cx.notify();
                            }),
                        ))
                        .child(option_chip(
                            "mask-mode-external",
                            "External file",
                            form.mask_mode == MaskMode::External,
                            cx.listener(|app, _e, _w, cx| {
                                app.set_mask_mode(MaskMode::External);
                                cx.notify();
                            }),
                        )),
                )
                .children(show_help.then(|| {
                    help_note("Mask legend: white = sharpen, black = protect sky/bokeh, gray = smooth blend.")
                }))
                .children((form.mask_mode == MaskMode::WholeImage).then(|| {
                    div()
                        .text_xs()
                        .text_color(Theme::TEXT_MUTED)
                        .child(format!(
                            "Detail sharpening applies uniformly across the whole photo{mask_inactive_note}."
                        ))
                }))
                .children((form.mask_mode == MaskMode::AutoCenter).then(|| {
                    let preview_opt = app.auto_mask_preview().cloned();
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .pt(px(4.0))
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .flex_wrap()
                                .items_center()
                                .gap(Theme::GAP_SM)
                                .children(preview_opt.map(|mask_img| {
                                    div()
                                        .w(px(140.0))
                                        .h(px(94.0))
                                        .rounded(Theme::RADIUS_SM)
                                        .border(Theme::BORDER_WIDTH)
                                        .border_color(Theme::BORDER_SUBTLE)
                                        .bg(Theme::BG_CANVAS)
                                        .overflow_hidden()
                                        .child(
                                            img(mask_img)
                                                .size_full()
                                                .object_fit(ObjectFit::Contain),
                                        )
                                }))
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap(px(6.0))
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(Theme::TEXT_MUTED)
                                                .child(format!(
                                                    "Built-in feathered radial center mask (no Photoshop needed){mask_inactive_note}"
                                                )),
                                        )
                                        .child(div().flex().flex_row().child(action_button(
                                            "btn-save-auto-mask",
                                            "Save mask preview...",
                                            true,
                                            false,
                                            cx.listener(|_app, _e, _w, cx| {
                                                BirdApp::save_auto_mask_preview(cx);
                                            }),
                                        ))),
                                ),
                        )
                        .child(stepper_row(
                            "auto-mask-radius",
                            "Center radius (%)",
                            format!("{}%", form.auto_mask_radius_pct),
                            field_error_for(status, "auto_mask_radius"),
                            cx.listener(|app, _e, _w, cx| {
                                app.step_auto_mask_radius(-5);
                                cx.notify();
                            }),
                            cx.listener(|app, _e, _w, cx| {
                                app.step_auto_mask_radius(5);
                                cx.notify();
                            }),
                        ))
                        .children(show_help.then(|| {
                            help_note("Size of the pure white (100% sharpen) center zone relative to half the image/crop edge.")
                        }))
                        .child(stepper_row(
                            "auto-mask-feather",
                            "Edge feather (%)",
                            format!("{}%", form.auto_mask_feather_pct),
                            field_error_for(status, "auto_mask_feather"),
                            cx.listener(|app, _e, _w, cx| {
                                app.step_auto_mask_feather(-5);
                                cx.notify();
                            }),
                            cx.listener(|app, _e, _w, cx| {
                                app.step_auto_mask_feather(5);
                                cx.notify();
                            }),
                        ))
                        .children(show_help.then(|| {
                            help_note("Width of the smooth gray cosine blend from the white center out to the black background.")
                        }))
                        .child(stepper_row(
                            "auto-mask-strength",
                            "Mask strength",
                            format!("{}%", form.mask_strength_text),
                            field_error_for(status, "mask_strength"),
                            cx.listener(|app, _e, _w, cx| {
                                app.step_mask_strength(-5);
                                cx.notify();
                            }),
                            cx.listener(|app, _e, _w, cx| {
                                app.step_mask_strength(5);
                                cx.notify();
                            }),
                        ))
                        .children(show_help.then(|| {
                            help_note("Maximum sharpening applied in white regions (100% = full Detail amount).")
                        }))
                }))
                .children((form.mask_mode == MaskMode::External).then(|| {
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .pt(px(4.0))
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .flex_wrap()
                                .gap(Theme::GAP_SM)
                                .items_center()
                                .child(action_button(
                                    "btn-finish-pick-mask",
                                    "Choose Mask...",
                                    true,
                                    false,
                                    cx.listener(|_app, _e, _w, cx| {
                                        BirdApp::choose_mask_file(cx);
                                    }),
                                ))
                                .children(form.mask_path.is_some().then(|| {
                                    action_button(
                                        "btn-finish-clear-mask",
                                        "Clear Mask",
                                        true,
                                        false,
                                        cx.listener(|app, _e, _w, cx| {
                                            app.clear_mask();
                                            cx.notify();
                                        }),
                                    )
                                }))
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(Theme::TEXT_MUTED)
                                        .child(format!("{mask_summary}{mask_inactive_note}")),
                                ),
                        )
                        .children(show_help.then(|| {
                            help_note("Load a custom PNG or TIFF grayscale mask (white = sharpen, black = protect sky/bokeh, gray = smooth blend).")
                        }))
                        .children(form.mask_path.is_some().then(|| {
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(6.0))
                                .child(stepper_row(
                                    "mask-strength",
                                    "Mask strength",
                                    format!("{}%", form.mask_strength_text),
                                    field_error_for(status, "mask_strength"),
                                    cx.listener(|app, _e, _w, cx| {
                                        app.step_mask_strength(-5);
                                        cx.notify();
                                    }),
                                    cx.listener(|app, _e, _w, cx| {
                                        app.step_mask_strength(5);
                                        cx.notify();
                                    }),
                                ))
                                .children(show_help.then(|| {
                                    help_note("Scales the mask's maximum sharpening effect (100% = full Detail amount in white areas).")
                                }))
                                .child(stepper_row(
                                    "mask-feather",
                                    "Mask feather (px)",
                                    format!("{} px", form.mask_feather_text),
                                    field_error_for(status, "mask_feather"),
                                    cx.listener(|app, _e, _w, cx| {
                                        app.step_mask_feather(-100);
                                        cx.notify();
                                    }),
                                    cx.listener(|app, _e, _w, cx| {
                                        app.step_mask_feather(100);
                                        cx.notify();
                                    }),
                                ))
                                .children(show_help.then(|| {
                                    help_note("Extra Gaussian blur in output pixels to soften hard mask edges.")
                                }))
                        }))
                })),
        );

    // Visual Crop card
    content = content.child(
        div()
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
                    .child(card_title("Crop"))
                    .child(option_chip(
                        "toggle-advanced",
                        if app.advanced_open() { "Hide" } else { "Show" },
                        app.advanced_open(),
                        cx.listener(|app, _e, _w, cx| {
                            app.toggle_advanced();
                            cx.notify();
                        }),
                    )),
            )
            .children(show_help.then(|| {
                help_note("Cropping BEFORE upscaling dramatically saves RAM, runtime, and disk space (a 50% crop sends 4× fewer pixels into the AI model).")
            }))
            .children(app.advanced_open().then(|| {
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .flex_wrap()
                            .gap(Theme::GAP_SM)
                            .items_center()
                            .child(option_chip(
                                "crop-full",
                                "Full",
                                selected_preset == Some(CropPreset::Full),
                                cx.listener(|app, _e, _w, cx| {
                                    app.set_crop_preset(CropPreset::Full);
                                    cx.notify();
                                }),
                            ))
                            .child(option_chip(
                                "crop-75",
                                "Center 75%",
                                selected_preset == Some(CropPreset::Center75),
                                cx.listener(|app, _e, _w, cx| {
                                    app.set_crop_preset(CropPreset::Center75);
                                    cx.notify();
                                }),
                            ))
                            .child(option_chip(
                                "crop-50",
                                "Center 50%",
                                selected_preset == Some(CropPreset::Center50),
                                cx.listener(|app, _e, _w, cx| {
                                    app.set_crop_preset(CropPreset::Center50);
                                    cx.notify();
                                }),
                            ))
                            .child(option_chip(
                                "crop-25",
                                "Center 25%",
                                selected_preset == Some(CropPreset::Center25),
                                cx.listener(|app, _e, _w, cx| {
                                    app.set_crop_preset(CropPreset::Center25);
                                    cx.notify();
                                }),
                            )),
                    )
                    .child(field_row(
                        "Dimensions",
                        crop_summary,
                        field_error_for(status, "crop"),
                    ))
                    .children(active_crop.filter(|_| dims.is_some()).map(|rect| {
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(6.0))
                            .child(stepper_row(
                                "crop-x",
                                "X offset (px)",
                                rect.x.to_string(),
                                None,
                                cx.listener(move |app, _e, _w, cx| {
                                    app.step_crop_x(-crop_step);
                                    cx.notify();
                                }),
                                cx.listener(move |app, _e, _w, cx| {
                                    app.step_crop_x(crop_step);
                                    cx.notify();
                                }),
                            ))
                            .child(stepper_row(
                                "crop-y",
                                "Y offset (px)",
                                rect.y.to_string(),
                                None,
                                cx.listener(move |app, _e, _w, cx| {
                                    app.step_crop_y(-crop_step);
                                    cx.notify();
                                }),
                                cx.listener(move |app, _e, _w, cx| {
                                    app.step_crop_y(crop_step);
                                    cx.notify();
                                }),
                            ))
                            .child(stepper_row(
                                "crop-w",
                                "Width (px)",
                                rect.width.to_string(),
                                None,
                                cx.listener(move |app, _e, _w, cx| {
                                    app.step_crop_width(-crop_step);
                                    cx.notify();
                                }),
                                cx.listener(move |app, _e, _w, cx| {
                                    app.step_crop_width(crop_step);
                                    cx.notify();
                                }),
                            ))
                            .child(stepper_row(
                                "crop-h",
                                "Height (px)",
                                rect.height.to_string(),
                                None,
                                cx.listener(move |app, _e, _w, cx| {
                                    app.step_crop_height(-crop_step);
                                    cx.notify();
                                }),
                                cx.listener(move |app, _e, _w, cx| {
                                    app.step_crop_height(crop_step);
                                    cx.notify();
                                }),
                            ))
                    }))
            })),
    );

    // Opt-in safety checkboxes
    content = content.child(
        div()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .child(checkbox_row(
                        "chk-allow-generative",
                        "Rescue: allow generative upscaling that may invent feather detail",
                        form.allow_generative,
                        cx.listener(|app, _e, _w, cx| {
                            app.toggle_allow_generative();
                            cx.notify();
                        }),
                    ))
                    .children(show_help.then(|| {
                        help_note("Required for Rescue (BSRGAN). Generative models can synthesize plausible feather texture not captured by the sensor.")
                    })),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .child(checkbox_row(
                        "chk-allow-4x",
                        "4x: allow 4x output (requires a small crop)",
                        form.allow_4x,
                        cx.listener(|app, _e, _w, cx| {
                            app.toggle_allow_4x();
                            cx.notify();
                        }),
                    ))
                    .children(show_help.then(|| {
                        help_note("Required for 4× models (16× total pixels). Crop tightly first to avoid excessive memory and disk usage.")
                    })),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .child(checkbox_row(
                        "chk-overwrite",
                        "Overwrite existing output file",
                        form.overwrite,
                        cx.listener(|app, _e, _w, cx| {
                            app.toggle_overwrite();
                            cx.notify();
                        }),
                    ))
                    .children(show_help.then(|| {
                        help_note("Allows replacing an existing file at the derived output path. Leave unchecked to protect previous exports.")
                    })),
            ),
    );

    // Honest model luminance / darktable grading note
    if show_help {
        content = content.child(
            div()
                .p(px(10.0))
                .rounded(Theme::RADIUS_SM)
                .border(Theme::BORDER_WIDTH)
                .border_color(Theme::BORDER_SUBTLE)
                .bg(Theme::BG_SURFACE)
                .child(help_note(
                    "Note: measured RealPLKSR output has a slight luminance lift (~+1.7 R / +1.6 G out of 255). Exported sRGB TIFFs intentionally leave creative contrast and color grading to darktable.",
                )),
        );
    }

    // Warnings / status banners
    if !warnings.is_empty() {
        content = content.child(warning_banner(&warnings));
    }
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
                "btn-finish-run",
                if app.submit_in_flight() {
                    "Running..."
                } else {
                    "Run Finish"
                },
                can_run,
                true,
                cx.listener(|app, _e, _w, cx| {
                    app.submit_finish_with_ctx(cx);
                    cx.notify();
                }),
            ))
            .child(action_button(
                "btn-finish-cancel",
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

    // Preview section with real rendered textures
    let layout = app.preview_layout();
    let input_state = app.preview_state_for(app.input_preview_path());
    let output_state = app.preview_state_for(app.output_preview_path());
    let output_label = output_preview_label(form, app.has_finish_result());

    let mut preview_row = div().flex().flex_row().gap(Theme::GAP_SM).w_full();
    match layout {
        PreviewLayout::SideBySide => {
            preview_row = preview_row
                .child(preview_card(
                    "Input preview",
                    input_state,
                    "Choose a TIFF or JPEG to preview",
                ))
                .child(preview_card(
                    output_label,
                    output_state,
                    "Run Finish to see output",
                ));
        }
        PreviewLayout::Before => {
            preview_row = preview_row.child(preview_card(
                "Input preview",
                input_state,
                "Choose a TIFF or JPEG to preview",
            ));
        }
        PreviewLayout::After => {
            preview_row = preview_row.child(preview_card(
                output_label,
                output_state,
                "Run Finish to see output",
            ));
        }
    }

    content = content.child(
        div()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .justify_between()
                    .items_center()
                    .child(card_title("Preview"))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .gap(px(4.0))
                            .child(option_chip(
                                "pv-side",
                                "Side by side",
                                layout == PreviewLayout::SideBySide,
                                cx.listener(|app, _e, _w, cx| {
                                    app.set_preview_layout(PreviewLayout::SideBySide);
                                    cx.notify();
                                }),
                            ))
                            .child(option_chip(
                                "pv-before",
                                "Before",
                                layout == PreviewLayout::Before,
                                cx.listener(|app, _e, _w, cx| {
                                    app.set_preview_layout(PreviewLayout::Before);
                                    cx.notify();
                                }),
                            ))
                            .child(option_chip(
                                "pv-after",
                                "After",
                                layout == PreviewLayout::After,
                                cx.listener(|app, _e, _w, cx| {
                                    app.set_preview_layout(PreviewLayout::After);
                                    cx.notify();
                                }),
                            )),
                    ),
            )
            .child(preview_row),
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

    #[test]
    fn run_disabled_reason_explains_state() {
        let status = FormStatus::NeedsSetup("Select an input file".into());
        assert_eq!(
            run_disabled_reason(&status, false).as_deref(),
            Some("Select an input file")
        );
        assert_eq!(
            run_disabled_reason(&FormStatus::Valid, true).as_deref(),
            Some("Job running...")
        );
        assert!(run_disabled_reason(&FormStatus::Valid, false).is_none());
    }
}
