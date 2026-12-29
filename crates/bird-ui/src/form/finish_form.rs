//! Pure view model for the Finish workflow form.

use std::collections::HashSet;
use std::path::PathBuf;

use bird_core::{
    CropRect, DetailConfig, FINISH_SCHEMA_VERSION, FinishConfig, MaskConfig, Mode, OutputConfig,
    OutputFormat, RunPolicy, TiffCompression, UpscaleModel, parse_centipx, validate_finish_fields,
};
use bird_models::ExecutionProvider;
use bird_workflow::derive_finish_output_path;

use super::{FieldError, FormStatus};

/// Editable state for the Finish workflow form.
#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(clippy::struct_excessive_bools)]
pub struct FinishForm {
    /// Selected input TIFF files.
    pub inputs: Vec<PathBuf>,
    /// Optional explicit output file (single-input mode).
    pub output: Option<PathBuf>,
    /// Optional output directory (required when multiple inputs are selected).
    pub output_dir: Option<PathBuf>,
    /// Currently selected preset name, if any.
    pub preset_ref: Option<String>,
    /// Processing mode (`Faithful` or `Rescue`).
    pub mode: Mode,
    /// Selected upscale model.
    pub model: UpscaleModel,
    /// Tile overlap in pixels (raw text).
    pub overlap_text: String,
    /// Detail sharpening amount `0..=100` (raw text).
    pub detail_amount_text: String,
    /// Detail radius in decimal pixels (raw text, parsed via `bird_core::parse_centipx`).
    pub detail_radius_text: String,
    /// Detail threshold `0..=16` (raw text).
    pub detail_threshold_text: String,
    /// Optional crop rectangle as `x,y,w,h` (raw text).
    pub crop_text: String,
    /// Optional foreground/subject mask path.
    pub mask_path: Option<PathBuf>,
    /// Mask strength `0..=100` (raw text).
    pub mask_strength_text: String,
    /// Mask feather in decimal pixels (raw text, parsed via `bird_core::parse_centipx`).
    pub mask_feather_text: String,
    /// Output container format.
    pub format: OutputFormat,
    /// TIFF compression setting.
    pub compression: TiffCompression,
    /// JPEG quality `85..=100` (raw text).
    pub jpeg_quality_text: String,
    /// Explicit opt-in for generative (Rescue) models. Never saved in presets.
    pub allow_generative: bool,
    /// Explicit opt-in for 4× upscaling. Never saved in presets.
    pub allow_4x: bool,
    /// Explicit opt-in to overwrite an existing output file. Never saved in presets.
    pub overwrite: bool,
    /// Preferred execution provider.
    pub ep: ExecutionProvider,
    dirty: bool,
    result_shown: bool,
}

impl Default for FinishForm {
    fn default() -> Self {
        let cfg = FinishConfig::faithful();
        Self {
            inputs: Vec::new(),
            output: None,
            output_dir: None,
            preset_ref: Some("faithful".to_string()),
            mode: cfg.mode,
            model: cfg.upscale_model,
            overlap_text: cfg.overlap.to_string(),
            detail_amount_text: cfg.detail.amount.to_string(),
            detail_radius_text: format_centipx(cfg.detail.radius_centipx),
            detail_threshold_text: cfg.detail.threshold.to_string(),
            crop_text: String::new(),
            mask_path: None,
            mask_strength_text: "100".to_string(),
            mask_feather_text: "0.00".to_string(),
            format: cfg.output.format,
            compression: cfg.output.compression,
            jpeg_quality_text: "95".to_string(),
            allow_generative: false,
            allow_4x: false,
            overwrite: false,
            ep: ExecutionProvider::Auto,
            dirty: false,
            result_shown: false,
        }
    }
}

impl FinishForm {
    /// Apply a loaded [`FinishConfig`] preset without ever enabling opt-in safety flags.
    pub fn apply_preset(&mut self, name: impl Into<String>, cfg: &FinishConfig) {
        self.preset_ref = Some(name.into());
        self.mode = cfg.mode;
        self.model = cfg.upscale_model;
        self.overlap_text = cfg.overlap.to_string();
        self.detail_amount_text = cfg.detail.amount.to_string();
        self.detail_radius_text = format_centipx(cfg.detail.radius_centipx);
        self.detail_threshold_text = cfg.detail.threshold.to_string();
        self.crop_text = cfg.crop.map_or_else(String::new, |c| {
            format!("{},{},{},{}", c.x, c.y, c.width, c.height)
        });
        if let Some(mask) = cfg.mask {
            self.mask_strength_text = mask.strength.to_string();
            self.mask_feather_text = format_centipx(mask.feather_centipx);
        }
        self.format = cfg.output.format;
        self.compression = cfg.output.compression;
        if let Some(q) = cfg.output.jpeg_quality {
            self.jpeg_quality_text = q.to_string();
        }
        // Opt-in safety flags are never turned on by presets.
        self.allow_generative = false;
        self.allow_4x = false;
        self.overwrite = false;
        self.mark_dirty();
    }

    /// Record that a result preview is now shown for the current field snapshot.
    pub const fn mark_result_shown(&mut self) {
        self.dirty = false;
        self.result_shown = true;
    }

    /// Mark the form as edited since the last displayed result.
    pub const fn mark_dirty(&mut self) {
        self.dirty = true;
    }

    /// Whether the form has been edited since the last displayed result.
    pub const fn is_dirty(&self) -> bool {
        self.dirty
    }

    /// Whether a previously displayed result is still fresh (not stale from edits).
    pub const fn shows_stale_result(&self) -> bool {
        self.result_shown && !self.dirty
    }

    /// Parse and validate all form fields using `bird_core::validate_finish_fields`.
    /// Performs no I/O and does not require `ImageDims`.
    ///
    /// # Errors
    /// Returns all collected [`FieldError`]s if any field is unparseable or violates policy.
    #[allow(clippy::too_many_lines)]
    pub fn validate_fields(&self) -> Result<(FinishConfig, RunPolicy), Vec<FieldError>> {
        let mut errors = Vec::new();

        let overlap = parse_u32_field(&self.overlap_text, "overlap", &mut errors);
        let detail_amount = parse_u8_field(&self.detail_amount_text, "detail_amount", &mut errors);
        let detail_radius = parse_centipx_field(
            &self.detail_radius_text,
            "detail_radius",
            20,
            200,
            &mut errors,
        );
        let detail_threshold =
            parse_u8_field(&self.detail_threshold_text, "detail_threshold", &mut errors);
        let crop = parse_crop_field(&self.crop_text, &mut errors);

        let mask = if self.mask_path.is_some() {
            let strength = parse_u8_field(&self.mask_strength_text, "mask_strength", &mut errors);
            let feather = parse_centipx_field(
                &self.mask_feather_text,
                "mask_feather",
                0,
                6400,
                &mut errors,
            );
            match (strength, feather) {
                (Some(s), Some(f)) => Some(MaskConfig {
                    strength: s,
                    feather_centipx: f,
                }),
                _ => None,
            }
        } else {
            None
        };

        let jpeg_quality = match self.format {
            OutputFormat::Jpeg => {
                parse_u8_field(&self.jpeg_quality_text, "jpeg_quality", &mut errors)
            }
            OutputFormat::Tiff16 => None,
        };

        if self.format == OutputFormat::Jpeg && self.compression != TiffCompression::None {
            errors.push(FieldError::new(
                "compression",
                "TIFF compression cannot be used with JPEG output",
            ));
        }

        if let Some(ref out_path) = self.output
            && !extension_matches_format(out_path, self.format)
        {
            errors.push(FieldError::new(
                "output",
                match self.format {
                    OutputFormat::Tiff16 => "TIFF output path must end in .tif or .tiff",
                    OutputFormat::Jpeg => "JPEG output path must end in .jpg or .jpeg",
                },
            ));
        }

        if self.inputs.len() > 1
            && let Some(ref dir) = self.output_dir
        {
            let mut seen = HashSet::new();
            for input in &self.inputs {
                let derived = derive_finish_output_path(input, dir, self.model, self.format);
                if !seen.insert(derived.clone()) {
                    errors.push(FieldError::new(
                        "output_dir",
                        format!("duplicate derived output path: {}", derived.display()),
                    ));
                }
            }
        }

        let policy = RunPolicy {
            allow_generative: self.allow_generative,
            allow_4x: self.allow_4x,
            overwrite: self.overwrite,
        };

        if !errors.is_empty() {
            return Err(errors);
        }

        let (Some(overlap), Some(amount), Some(radius_centipx), Some(threshold)) =
            (overlap, detail_amount, detail_radius, detail_threshold)
        else {
            return Err(errors);
        };

        let cfg = FinishConfig {
            schema_version: FINISH_SCHEMA_VERSION,
            mode: self.mode,
            upscale_model: self.model,
            overlap,
            detail: DetailConfig {
                amount,
                radius_centipx,
                threshold,
            },
            crop,
            mask,
            output: OutputConfig {
                format: self.format,
                compression: self.compression,
                jpeg_quality,
            },
        };

        if let Err(err) = validate_finish_fields(&cfg, policy) {
            let msg = err.to_string();
            let field = classify_finish_core_error(&msg);
            errors.push(FieldError::new(field, msg));
            return Err(errors);
        }

        Ok((cfg, policy))
    }

    /// Compute the overall readiness status for this form.
    pub fn form_status(&self) -> FormStatus {
        if self.inputs.is_empty() {
            return FormStatus::NeedsSetup("Select at least one input TIFF or JPEG".to_string());
        }
        if self.inputs.len() > 1 && self.output_dir.is_none() {
            return FormStatus::NeedsSetup(
                "Select an output directory for batch Finish".to_string(),
            );
        }
        match self.validate_fields() {
            Ok(_) => FormStatus::Valid,
            Err(errors) => FormStatus::Invalid(errors),
        }
    }
}

fn format_centipx(centipx: u32) -> String {
    format!("{}.{:02}", centipx / 100, centipx % 100)
}

fn parse_u32_field(text: &str, field: &str, errors: &mut Vec<FieldError>) -> Option<u32> {
    text.trim().parse::<u32>().map_or_else(
        |_| {
            errors.push(FieldError::new(field, format!("invalid integer: '{text}'")));
            None
        },
        Some,
    )
}

fn parse_u8_field(text: &str, field: &str, errors: &mut Vec<FieldError>) -> Option<u8> {
    text.trim().parse::<u8>().map_or_else(
        |_| {
            errors.push(FieldError::new(
                field,
                format!("invalid integer (0-255): '{text}'"),
            ));
            None
        },
        Some,
    )
}

fn parse_centipx_field(
    text: &str,
    field: &str,
    min: u32,
    max: u32,
    errors: &mut Vec<FieldError>,
) -> Option<u32> {
    match parse_centipx(text.trim(), min, max) {
        Ok(v) => Some(v),
        Err(e) => {
            errors.push(FieldError::new(field, e.to_string()));
            None
        }
    }
}

fn parse_crop_field(text: &str, errors: &mut Vec<FieldError>) -> Option<CropRect> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    let parts: Vec<&str> = trimmed.split(',').map(str::trim).collect();
    if parts.len() != 4 {
        errors.push(FieldError::new(
            "crop",
            "crop must be empty or 'x,y,w,h'".to_string(),
        ));
        return None;
    }
    let parsed: Result<Vec<u32>, _> = parts.iter().map(|p| p.parse::<u32>()).collect();
    parsed.map_or_else(
        |_| {
            errors.push(FieldError::new(
                "crop",
                "crop values must be non-negative integers".to_string(),
            ));
            None
        },
        |vals| {
            Some(CropRect {
                x: vals[0],
                y: vals[1],
                width: vals[2],
                height: vals[3],
            })
        },
    )
}

fn extension_matches_format(path: &std::path::Path, format: OutputFormat) -> bool {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase);
    match format {
        OutputFormat::Tiff16 => matches!(ext.as_deref(), Some("tif" | "tiff")),
        OutputFormat::Jpeg => matches!(ext.as_deref(), Some("jpg" | "jpeg")),
    }
}

fn classify_finish_core_error(msg: &str) -> &'static str {
    let lower = msg.to_ascii_lowercase();
    if lower.contains("generative") || lower.contains("rescue") {
        "allow_generative"
    } else if lower.contains("4x") || lower.contains("allow_4x") {
        "allow_4x"
    } else if lower.contains("overlap") {
        "overlap"
    } else if lower.contains("radius") {
        "detail_radius"
    } else if lower.contains("feather") {
        "mask_feather"
    } else if lower.contains("jpeg") || lower.contains("quality") {
        "jpeg_quality"
    } else if lower.contains("compression") {
        "compression"
    } else if lower.contains("mode") || lower.contains("model") {
        "model"
    } else {
        "config"
    }
}

#[cfg(test)]
#[allow(clippy::field_reassign_with_default)]
mod tests {
    use super::*;

    #[test]
    fn default_finish_form_fields_are_valid_faithful_but_status_needs_setup() {
        let f = FinishForm::default();
        let (cfg, policy) = f.validate_fields().unwrap();
        assert_eq!(cfg.mode, Mode::Faithful);
        assert_eq!(cfg.upscale_model, UpscaleModel::RealPlkSrX2);
        assert!(!policy.allow_generative && !policy.allow_4x && !policy.overwrite);
        assert!(matches!(f.form_status(), FormStatus::NeedsSetup(_)));
    }

    #[test]
    fn rescue_without_checkbox_is_invalid_with_field_error() {
        let mut f = FinishForm::default();
        f.mode = Mode::Rescue;
        f.model = UpscaleModel::BsrGanX2;
        f.allow_generative = false;
        let errors = f.validate_fields().unwrap_err();
        assert!(errors.iter().any(|e| e.field == "allow_generative"));
    }

    #[test]
    fn changed_field_marks_form_dirty_and_clears_stale_result() {
        let mut f = FinishForm::default();
        f.mark_result_shown();
        assert!(f.shows_stale_result());
        f.detail_amount_text = "30".into();
        f.mark_dirty();
        assert!(f.is_dirty());
        assert!(!f.shows_stale_result());
    }

    #[test]
    fn four_x_requires_allow_4x() {
        let mut f = FinishForm::default();
        f.model = UpscaleModel::RealPlkSrX4;
        f.allow_4x = false;
        let errors = f.validate_fields().unwrap_err();
        assert!(errors.iter().any(|e| e.field == "allow_4x"));

        f.allow_4x = true;
        assert!(f.validate_fields().is_ok());
    }

    #[test]
    fn centipx_fields_parse_and_reject_invalid() {
        let mut f = FinishForm::default();
        f.detail_radius_text = "0.8".into();
        f.mask_path = Some(PathBuf::from("mask.png"));
        f.mask_feather_text = "8.0".into();
        let (cfg, _) = f.validate_fields().unwrap();
        assert_eq!(cfg.detail.radius_centipx, 80);
        assert_eq!(cfg.mask.unwrap().feather_centipx, 800);

        f.mask_feather_text = "64.01".into();
        assert!(f.validate_fields().is_err());

        f.mask_feather_text = "1.234".into();
        assert!(f.validate_fields().is_err());
    }

    #[test]
    fn deflate_compression_rejected_with_jpeg() {
        let mut f = FinishForm::default();
        f.format = OutputFormat::Jpeg;
        f.compression = TiffCompression::Deflate;
        let errors = f.validate_fields().unwrap_err();
        assert!(errors.iter().any(|e| e.field == "compression"));
    }

    #[test]
    fn mode_model_mismatch_is_invalid() {
        let mut f = FinishForm::default();
        f.mode = Mode::Faithful;
        f.model = UpscaleModel::BsrGanX2;
        assert!(f.validate_fields().is_err());
    }

    #[test]
    fn crop_text_parses_or_defaults_none() {
        let mut f = FinishForm::default();
        f.crop_text = "   ".into();
        assert!(f.validate_fields().unwrap().0.crop.is_none());

        f.crop_text = "10, 20, 300, 400".into();
        let crop = f.validate_fields().unwrap().0.crop.unwrap();
        assert_eq!(crop.x, 10);
        assert_eq!(crop.y, 20);
        assert_eq!(crop.width, 300);
        assert_eq!(crop.height, 400);

        f.crop_text = "bad".into();
        let errors = f.validate_fields().unwrap_err();
        assert!(errors.iter().any(|e| e.field == "crop"));
    }

    #[test]
    fn output_extension_must_match_format() {
        let mut f = FinishForm::default();
        f.output = Some(PathBuf::from("out.jpg"));
        f.format = OutputFormat::Tiff16;
        let errors = f.validate_fields().unwrap_err();
        assert!(errors.iter().any(|e| e.field == "output"));

        f.output = Some(PathBuf::from("out.tif"));
        assert!(f.validate_fields().is_ok());
    }

    #[test]
    fn multi_file_rejects_duplicate_derived_outputs() {
        let mut f = FinishForm::default();
        f.inputs = vec![PathBuf::from("/a/bird.tif"), PathBuf::from("/b/bird.tif")];
        f.output_dir = Some(PathBuf::from("/out"));
        let errors = f.validate_fields().unwrap_err();
        assert!(errors.iter().any(|e| e.field == "output_dir"));
    }

    #[test]
    fn apply_preset_never_enables_opt_in_flags() {
        let mut f = FinishForm::default();
        f.allow_generative = true;
        f.allow_4x = true;
        f.overwrite = true;
        let rescue = FinishConfig {
            mode: Mode::Rescue,
            upscale_model: UpscaleModel::BsrGanX2,
            ..FinishConfig::faithful()
        };
        f.apply_preset("rescue", &rescue);
        assert!(!f.allow_generative);
        assert!(!f.allow_4x);
        assert!(!f.overwrite);
    }
}
