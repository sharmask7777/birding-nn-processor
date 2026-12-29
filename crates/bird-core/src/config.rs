//! Finish recipe configuration, exact centipixel parsing, and policy validation.

use serde::{Deserialize, Serialize};

use crate::{
    CoreError, CropRect, ImageDims, MAX_OUTPUT_PIXELS, MAX_SOURCE_PIXELS, Mode, UpscaleModel,
};

/// Schema version for finish recipe TOML files.
pub const FINISH_SCHEMA_VERSION: u32 = 1;

/// Minimum allowed detail amount.
pub const MIN_DETAIL_AMOUNT: u8 = 0;
/// Maximum allowed detail amount.
pub const MAX_DETAIL_AMOUNT: u8 = 100;
/// Minimum allowed detail radius in centipixels (`0.20` px).
pub const MIN_DETAIL_RADIUS_CENTIPX: u32 = 20;
/// Maximum allowed detail radius in centipixels (`2.00` px).
pub const MAX_DETAIL_RADIUS_CENTIPX: u32 = 200;
/// Maximum allowed detail threshold.
pub const MAX_DETAIL_THRESHOLD: u8 = 16;

/// Maximum allowed mask strength.
pub const MAX_MASK_STRENGTH: u8 = 100;
/// Minimum allowed mask feather in centipixels (`0.00` px).
pub const MIN_MASK_FEATHER_CENTIPX: u32 = 0;
/// Maximum allowed mask feather in centipixels (`64.00` px).
pub const MAX_MASK_FEATHER_CENTIPX: u32 = 6400;

/// Minimum allowed JPEG quality.
pub const MIN_JPEG_QUALITY: u8 = 85;
/// Maximum allowed JPEG quality.
pub const MAX_JPEG_QUALITY: u8 = 100;

/// Output container/encoding format for finish.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutputFormat {
    /// 16-bit unsigned integer RGB TIFF.
    Tiff16,
    /// 8-bit RGB JPEG (4:4:4 chroma subsampling).
    Jpeg,
}

/// Optional compression for TIFF output.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TiffCompression {
    /// Uncompressed TIFF (default).
    #[default]
    None,
    /// Deflate with horizontal differencing predictor.
    Deflate,
}

/// Post-upscale detail enhancement configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DetailConfig {
    /// Sharpening strength in `0..=100`.
    pub amount: u8,
    /// Radius in centipixels (`20..=200`, i.e., `0.20..=2.00` px).
    pub radius_centipx: u32,
    /// Threshold in `0..=16`.
    pub threshold: u8,
}

impl Default for DetailConfig {
    fn default() -> Self {
        Self {
            amount: 20,
            radius_centipx: 80,
            threshold: 2,
        }
    }
}

/// Optional foreground/subject mask configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MaskConfig {
    /// Blend strength in `0..=100`.
    pub strength: u8,
    /// Feather radius in centipixels (`0..=6400`, i.e., `0.00..=64.00` px).
    pub feather_centipx: u32,
}

impl Default for MaskConfig {
    fn default() -> Self {
        Self {
            strength: 100,
            feather_centipx: 0,
        }
    }
}

/// Output format, compression, and quality configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OutputConfig {
    /// Output format.
    pub format: OutputFormat,
    /// Optional TIFF compression (defaults to [`TiffCompression::None`]).
    #[serde(default)]
    pub compression: TiffCompression,
    /// Optional JPEG quality in `85..=100`.
    #[serde(default)]
    pub jpeg_quality: Option<u8>,
}

impl Default for OutputConfig {
    fn default() -> Self {
        Self {
            format: OutputFormat::Tiff16,
            compression: TiffCompression::None,
            jpeg_quality: None,
        }
    }
}

/// Runtime safety policy gates supplied by the CLI or UI.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RunPolicy {
    /// Permits generative models (`BSRGAN` / `Mode::Rescue`).
    pub allow_generative: bool,
    /// Permits 4× upscaling models.
    pub allow_4x: bool,
    /// Permits overwriting an existing output file.
    pub overwrite: bool,
}

/// Complete finish recipe configuration (schema version `1`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FinishConfig {
    /// Schema version; must equal [`FINISH_SCHEMA_VERSION`] (`1`).
    pub schema_version: u32,
    /// Processing mode (`faithful` or `rescue`).
    pub mode: Mode,
    /// Selected upscaling model.
    pub upscale_model: UpscaleModel,
    /// Input-space tile overlap in pixels (multiple of 8, `<= tile / 2`).
    pub overlap: u32,
    /// Optional source-space crop rectangle.
    #[serde(default)]
    pub crop: Option<CropRect>,
    /// Post-upscale detail settings.
    #[serde(default)]
    pub detail: DetailConfig,
    /// Optional mask settings.
    #[serde(default)]
    pub mask: Option<MaskConfig>,
    /// Output encoding settings.
    pub output: OutputConfig,
}

impl FinishConfig {
    /// Default faithful 2× finish recipe (`realplksr_x2`).
    #[must_use]
    pub const fn faithful() -> Self {
        Self {
            schema_version: FINISH_SCHEMA_VERSION,
            mode: Mode::Faithful,
            upscale_model: UpscaleModel::RealPlkSrX2,
            overlap: 64,
            crop: None,
            detail: DetailConfig {
                amount: 20,
                radius_centipx: 80,
                threshold: 2,
            },
            mask: None,
            output: OutputConfig {
                format: OutputFormat::Tiff16,
                compression: TiffCompression::None,
                jpeg_quality: None,
            },
        }
    }

    /// Default faithful 4× finish recipe (`realplksr_x4`).
    #[must_use]
    pub const fn faithful_4x() -> Self {
        Self {
            schema_version: FINISH_SCHEMA_VERSION,
            mode: Mode::Faithful,
            upscale_model: UpscaleModel::RealPlkSrX4,
            overlap: 64,
            crop: None,
            detail: DetailConfig {
                amount: 20,
                radius_centipx: 80,
                threshold: 2,
            },
            mask: None,
            output: OutputConfig {
                format: OutputFormat::Tiff16,
                compression: TiffCompression::None,
                jpeg_quality: None,
            },
        }
    }
}

/// Validated finish recipe with resolved crop and checked output dimensions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidatedFinish {
    /// The validated configuration.
    pub config: FinishConfig,
    /// Resolved source-space crop rectangle (defaults to full input).
    pub crop: CropRect,
    /// Checked output image dimensions.
    pub output_dims: ImageDims,
}

/// Parses an exact decimal pixel string with up to 2 fractional digits into integer centipixels.
///
/// No floating-point arithmetic is used. Rejects empty strings, signs, non-digits,
/// more than 2 fractional digits, overflow, and values outside `min..=max`.
///
/// # Errors
/// Returns [`CoreError::InvalidConfig`] if `s` is malformed or outside `min..=max`.
pub fn parse_centipx(s: &str, min: u32, max: u32) -> Result<u32, CoreError> {
    if s.is_empty() {
        return Err(CoreError::InvalidConfig(
            "pixel value must not be empty".to_owned(),
        ));
    }
    let (int_part, frac_part) = match s.split_once('.') {
        Some((i, f)) => (i, Some(f)),
        None => (s, None),
    };
    if int_part.is_empty() || !int_part.bytes().all(|b| b.is_ascii_digit()) {
        return Err(CoreError::InvalidConfig(format!(
            "invalid pixel value: '{s}'"
        )));
    }
    let whole: u32 = int_part
        .parse()
        .map_err(|_| CoreError::InvalidConfig(format!("invalid pixel value: '{s}'")))?;
    let frac: u32 = match frac_part {
        None => 0,
        Some(f) if f.is_empty() || f.len() > 2 || !f.bytes().all(|b| b.is_ascii_digit()) => {
            return Err(CoreError::InvalidConfig(format!(
                "pixel value '{s}' must have at most 2 decimal places"
            )));
        }
        Some(f) if f.len() == 1 => {
            let d: u32 = f
                .parse()
                .map_err(|_| CoreError::InvalidConfig(format!("invalid pixel value: '{s}'")))?;
            d * 10
        }
        Some(f) => f
            .parse()
            .map_err(|_| CoreError::InvalidConfig(format!("invalid pixel value: '{s}'")))?,
    };
    let value = whole
        .checked_mul(100)
        .and_then(|v| v.checked_add(frac))
        .ok_or_else(|| CoreError::InvalidConfig(format!("pixel value overflow: '{s}'")))?;
    if value < min || value > max {
        return Err(CoreError::InvalidConfig(format!(
            "pixel value '{s}' ({value} centipx) out of range {min}..={max}"
        )));
    }
    Ok(value)
}

/// Validates finish recipe fields and runtime policy gates without needing image dimensions.
///
/// Order: schema version -> mode/model bijection -> runtime opt-in flags -> overlap
/// -> detail -> mask -> output (`jpeg_quality` and compression compatibility).
///
/// # Errors
/// Returns [`CoreError::InvalidConfig`] if any field or policy gate fails.
pub fn validate_finish_fields(cfg: &FinishConfig, policy: RunPolicy) -> Result<(), CoreError> {
    if cfg.schema_version != FINISH_SCHEMA_VERSION {
        return Err(CoreError::InvalidConfig(format!(
            "unsupported schema_version {} (expected {FINISH_SCHEMA_VERSION})",
            cfg.schema_version
        )));
    }

    let is_gen = cfg.upscale_model.is_generative();
    match (cfg.mode, is_gen) {
        (Mode::Faithful, false) | (Mode::Rescue, true) => {}
        (Mode::Faithful, true) => {
            return Err(CoreError::InvalidConfig(
                "mode 'faithful' cannot be paired with a generative BSRGAN model".to_owned(),
            ));
        }
        (Mode::Rescue, false) => {
            return Err(CoreError::InvalidConfig(
                "mode 'rescue' cannot be paired with a non-generative RealPLKSR model".to_owned(),
            ));
        }
    }

    if is_gen && !policy.allow_generative {
        return Err(CoreError::InvalidConfig(
            "rescue/BSRGAN requires allow_generative opt-in".to_owned(),
        ));
    }

    if cfg.upscale_model.scale() == 4 && !policy.allow_4x {
        return Err(CoreError::InvalidConfig(
            "4x upscaling requires allow_4x opt-in".to_owned(),
        ));
    }

    let tile = cfg.upscale_model.tile();
    if !cfg.overlap.is_multiple_of(8) {
        return Err(CoreError::InvalidConfig(format!(
            "overlap {} must be a multiple of 8",
            cfg.overlap
        )));
    }
    if cfg.overlap > tile / 2 {
        return Err(CoreError::InvalidConfig(format!(
            "overlap {} exceeds half tile size {}",
            cfg.overlap,
            tile / 2
        )));
    }

    if cfg.detail.amount > MAX_DETAIL_AMOUNT {
        return Err(CoreError::InvalidConfig(format!(
            "detail.amount {} out of range {MIN_DETAIL_AMOUNT}..={MAX_DETAIL_AMOUNT}",
            cfg.detail.amount
        )));
    }
    if cfg.detail.radius_centipx < MIN_DETAIL_RADIUS_CENTIPX
        || cfg.detail.radius_centipx > MAX_DETAIL_RADIUS_CENTIPX
    {
        return Err(CoreError::InvalidConfig(format!(
            "detail.radius_centipx {} out of range {MIN_DETAIL_RADIUS_CENTIPX}..={MAX_DETAIL_RADIUS_CENTIPX}",
            cfg.detail.radius_centipx
        )));
    }
    if cfg.detail.threshold > MAX_DETAIL_THRESHOLD {
        return Err(CoreError::InvalidConfig(format!(
            "detail.threshold {} out of range 0..={MAX_DETAIL_THRESHOLD}",
            cfg.detail.threshold
        )));
    }

    if let Some(mask) = cfg.mask {
        if mask.strength > MAX_MASK_STRENGTH {
            return Err(CoreError::InvalidConfig(format!(
                "mask.strength {} out of range 0..={MAX_MASK_STRENGTH}",
                mask.strength
            )));
        }
        if mask.feather_centipx > MAX_MASK_FEATHER_CENTIPX {
            return Err(CoreError::InvalidConfig(format!(
                "mask.feather_centipx {} out of range {MIN_MASK_FEATHER_CENTIPX}..={MAX_MASK_FEATHER_CENTIPX}",
                mask.feather_centipx
            )));
        }
    }

    if let Some(q) = cfg.output.jpeg_quality
        && !(MIN_JPEG_QUALITY..=MAX_JPEG_QUALITY).contains(&q)
    {
        return Err(CoreError::InvalidConfig(format!(
            "output.jpeg_quality {q} out of range {MIN_JPEG_QUALITY}..={MAX_JPEG_QUALITY}"
        )));
    }
    if cfg.output.format == OutputFormat::Jpeg && cfg.output.compression == TiffCompression::Deflate
    {
        return Err(CoreError::InvalidConfig(
            "TIFF deflate compression is not valid with jpeg output".to_owned(),
        ));
    }

    Ok(())
}

/// Validates finish recipe fields, policy gates, source pixel budget, crop, and output budget.
///
/// # Errors
/// Returns [`CoreError`] if field validation, policy gates, bounds, or pixel budgets fail.
pub fn validate_finish(
    cfg: &FinishConfig,
    policy: RunPolicy,
    input: ImageDims,
) -> Result<ValidatedFinish, CoreError> {
    validate_finish_fields(cfg, policy)?;

    if input.pixel_count() > MAX_SOURCE_PIXELS {
        return Err(CoreError::SourceBudgetExceeded);
    }

    let crop = match cfg.crop {
        Some(c) => c.validate_within(input)?,
        None => CropRect {
            x: 0,
            y: 0,
            width: input.width(),
            height: input.height(),
        },
    };

    let output_dims = crop.scaled_dims(cfg.upscale_model.scale())?;
    if output_dims.pixel_count() > MAX_OUTPUT_PIXELS {
        return Err(CoreError::OutputBudgetExceeded);
    }

    Ok(ValidatedFinish {
        config: cfg.clone(),
        crop,
        output_dims,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_presets_parse_and_validate() {
        let f: FinishConfig =
            toml::from_str(include_str!("../../../presets/finish/faithful.toml")).unwrap();
        assert_eq!(f.upscale_model, UpscaleModel::RealPlkSrX2);
        validate_finish_fields(&f, RunPolicy::default()).unwrap();

        let r: FinishConfig =
            toml::from_str(include_str!("../../../presets/finish/rescue.toml")).unwrap();
        assert_eq!(r.upscale_model, UpscaleModel::BsrGanX2);
        assert!(validate_finish_fields(&r, RunPolicy::default()).is_err());
        validate_finish_fields(
            &r,
            RunPolicy {
                allow_generative: true,
                ..RunPolicy::default()
            },
        )
        .unwrap();
    }

    #[test]
    fn rescue_without_opt_in_is_rejected() {
        let mut cfg = FinishConfig::faithful();
        cfg.mode = Mode::Rescue;
        cfg.upscale_model = UpscaleModel::BsrGanX2;
        let err = validate_finish(
            &cfg,
            RunPolicy::default(),
            ImageDims::new(100, 100).unwrap(),
        )
        .unwrap_err();
        assert!(matches!(err, CoreError::InvalidConfig(ref m) if m.contains("allow_generative")));
    }

    #[test]
    fn four_x_requires_opt_in() {
        let cfg = FinishConfig::faithful_4x();
        assert!(
            validate_finish(
                &cfg,
                RunPolicy::default(),
                ImageDims::new(100, 100).unwrap()
            )
            .is_err()
        );
        assert!(
            validate_finish(
                &cfg,
                RunPolicy {
                    allow_4x: true,
                    ..RunPolicy::default()
                },
                ImageDims::new(100, 100).unwrap()
            )
            .is_ok()
        );
    }

    #[test]
    fn mode_model_mismatch_is_always_rejected() {
        let mut cfg = FinishConfig::faithful();
        cfg.upscale_model = UpscaleModel::BsrGanX2;
        assert!(
            validate_finish(
                &cfg,
                RunPolicy {
                    allow_generative: true,
                    ..RunPolicy::default()
                },
                ImageDims::new(100, 100).unwrap()
            )
            .is_err()
        );
        let mut cfg2 = FinishConfig::faithful();
        cfg2.mode = Mode::Rescue;
        cfg2.upscale_model = UpscaleModel::RealPlkSrX2;
        assert!(
            validate_finish(
                &cfg2,
                RunPolicy {
                    allow_generative: true,
                    ..RunPolicy::default()
                },
                ImageDims::new(100, 100).unwrap()
            )
            .is_err()
        );
    }

    #[test]
    fn parse_centipx_exact_and_rejects_bad_input() {
        assert_eq!(parse_centipx("0", 0, 6400).unwrap(), 0);
        assert_eq!(parse_centipx("0.2", 20, 200).unwrap(), 20);
        assert_eq!(parse_centipx("0.80", 20, 200).unwrap(), 80);
        assert_eq!(parse_centipx("2.00", 20, 200).unwrap(), 200);
        assert_eq!(parse_centipx("64", 0, 6400).unwrap(), 6400);
        assert!(parse_centipx("", 0, 100).is_err());
        assert!(parse_centipx("0.123", 0, 100).is_err());
        assert!(parse_centipx("-1.0", 0, 100).is_err());
        assert!(parse_centipx("0.19", 20, 200).is_err());
        assert!(parse_centipx("2.01", 20, 200).is_err());
    }

    #[test]
    fn validation_rejects_overlap_schema_detail_mask_jpeg_deflate_and_budgets() {
        let img = ImageDims::new(100, 100).unwrap();
        let mut cfg = FinishConfig::faithful();
        cfg.schema_version = 2;
        assert!(validate_finish_fields(&cfg, RunPolicy::default()).is_err());

        cfg = FinishConfig::faithful();
        cfg.overlap = 65;
        assert!(validate_finish_fields(&cfg, RunPolicy::default()).is_err());
        cfg.overlap = 264;
        assert!(validate_finish_fields(&cfg, RunPolicy::default()).is_err());

        cfg = FinishConfig::faithful();
        cfg.detail.amount = 101;
        assert!(validate_finish_fields(&cfg, RunPolicy::default()).is_err());
        cfg.detail = DetailConfig {
            amount: 20,
            radius_centipx: 19,
            threshold: 2,
        };
        assert!(validate_finish_fields(&cfg, RunPolicy::default()).is_err());
        cfg.detail = DetailConfig {
            amount: 20,
            radius_centipx: 80,
            threshold: 17,
        };
        assert!(validate_finish_fields(&cfg, RunPolicy::default()).is_err());

        cfg = FinishConfig::faithful();
        cfg.mask = Some(MaskConfig {
            strength: 101,
            feather_centipx: 0,
        });
        assert!(validate_finish_fields(&cfg, RunPolicy::default()).is_err());
        cfg.mask = Some(MaskConfig {
            strength: 50,
            feather_centipx: 6401,
        });
        assert!(validate_finish_fields(&cfg, RunPolicy::default()).is_err());

        cfg = FinishConfig::faithful();
        cfg.output.jpeg_quality = Some(84);
        assert!(validate_finish_fields(&cfg, RunPolicy::default()).is_err());
        cfg.output = OutputConfig {
            format: OutputFormat::Jpeg,
            compression: TiffCompression::Deflate,
            jpeg_quality: Some(92),
        };
        assert!(validate_finish_fields(&cfg, RunPolicy::default()).is_err());

        cfg = FinishConfig::faithful();
        cfg.crop = Some(CropRect {
            x: 0,
            y: 0,
            width: 0,
            height: 10,
        });
        assert!(matches!(
            validate_finish(&cfg, RunPolicy::default(), img),
            Err(CoreError::CropOutOfBounds)
        ));
        cfg.crop = Some(CropRect {
            x: 90,
            y: 0,
            width: 20,
            height: 10,
        });
        assert!(matches!(
            validate_finish(&cfg, RunPolicy::default(), img),
            Err(CoreError::CropOutOfBounds)
        ));

        cfg = FinishConfig::faithful();
        let too_big_src = ImageDims::new(10_000, 5_001).unwrap();
        assert!(matches!(
            validate_finish(&cfg, RunPolicy::default(), too_big_src),
            Err(CoreError::SourceBudgetExceeded)
        ));
        let ok_src_big_out = ImageDims::new(6_000, 5_000).unwrap(); // 30 MP * 4 = 120 MP > 100 MP
        assert!(matches!(
            validate_finish(&cfg, RunPolicy::default(), ok_src_big_out),
            Err(CoreError::OutputBudgetExceeded)
        ));
    }

    #[test]
    fn toml_roundtrip_and_unknown_field_rejection() {
        let cfg = FinishConfig::faithful();
        let text = toml::to_string(&cfg).unwrap();
        let parsed: FinishConfig = toml::from_str(&text).unwrap();
        assert_eq!(parsed, cfg);
        assert_eq!(
            RunPolicy::default(),
            RunPolicy {
                allow_generative: false,
                allow_4x: false,
                overwrite: false,
            }
        );

        let bad = format!("{text}\nextra_field = true\n");
        assert!(toml::from_str::<FinishConfig>(&bad).is_err());
    }
}
