//! Pure configuration types and validation for the Prepare (CR3 to linear DNG) workflow.

use serde::{Deserialize, Serialize};

use crate::{CoreError, ModelId, RunPolicy};

/// Supported schema version for [`PrepareConfig`].
pub const PREPARE_SCHEMA_VERSION: u32 = 1;

/// Default tile overlap in sensor pixels for Prepare.
pub const DEFAULT_PREPARE_OVERLAP: u32 = 64;

/// Minimum allowed tile overlap in sensor pixels.
pub const MIN_PREPARE_OVERLAP: u32 = 16;

/// Maximum allowed tile overlap in sensor pixels.
pub const MAX_PREPARE_OVERLAP: u32 = 512;

/// Validated output format for the Prepare workflow.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PrepareOutput {
    /// Uncompressed 16-bit linear DNG.
    LinearDng,
}

/// Raw deserializable configuration for the Prepare workflow.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PrepareConfig {
    /// Configuration schema version (must be `1`).
    pub schema_version: u32,
    /// RAW denoise/demosaic model name (must be `"okeinla"` in v1).
    pub raw_model: String,
    /// Tile overlap in sensor pixels (multiple of 16, `16..=512`).
    pub overlap: u32,
    /// Whether to preserve camera orientation metadata (must be `true` in v1).
    pub keep_orientation: bool,
    /// Output container format (must be `"linear-dng"`).
    pub output: String,
}

impl Default for PrepareConfig {
    fn default() -> Self {
        Self {
            schema_version: PREPARE_SCHEMA_VERSION,
            raw_model: "okeinla".to_owned(),
            overlap: DEFAULT_PREPARE_OVERLAP,
            keep_orientation: true,
            output: "linear-dng".to_owned(),
        }
    }
}

/// Validated, strongly-typed Prepare configuration ready for pipeline execution.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ValidatedPrepare {
    /// Resolved raw-denoise model identifier.
    pub raw_model: ModelId,
    /// Validated tile overlap in sensor pixels (`16..=512`, multiple of 16).
    pub overlap: u32,
    /// Validated output format (`LinearDng`).
    pub output: PrepareOutput,
    /// Whether camera orientation metadata is preserved (`true` in v1).
    pub keep_orientation: bool,
}

/// Validate a [`PrepareConfig`] against v1 invariants and runtime policy.
///
/// # Errors
///
/// Returns [`CoreError::InvalidConfig`] if any field violates schema, model,
/// overlap, orientation, or output constraints.
pub fn validate_prepare(
    cfg: &PrepareConfig,
    _policy: RunPolicy,
) -> Result<ValidatedPrepare, CoreError> {
    if cfg.schema_version != PREPARE_SCHEMA_VERSION {
        return Err(CoreError::InvalidConfig(
            "unsupported prepare schema_version".to_owned(),
        ));
    }

    let raw_model = match cfg.raw_model.as_str() {
        "okeinla" => ModelId::Okeinla,
        _ => {
            return Err(CoreError::InvalidConfig(
                "raw_model must be okeinla".to_owned(),
            ));
        }
    };

    if cfg.overlap < MIN_PREPARE_OVERLAP
        || cfg.overlap > MAX_PREPARE_OVERLAP
        || !cfg.overlap.is_multiple_of(16)
    {
        return Err(CoreError::InvalidConfig(
            "prepare overlap must be a multiple of 16 in 16..=512".to_owned(),
        ));
    }

    if !cfg.keep_orientation {
        return Err(CoreError::InvalidConfig(
            "keep_orientation must be true in v1".to_owned(),
        ));
    }

    let output = match cfg.output.as_str() {
        "linear-dng" => PrepareOutput::LinearDng,
        _ => {
            return Err(CoreError::InvalidConfig(
                "prepare output must be linear-dng".to_owned(),
            ));
        }
    };

    Ok(ValidatedPrepare {
        raw_model,
        overlap: cfg.overlap,
        output,
        keep_orientation: cfg.keep_orientation,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_is_valid() {
        let cfg = PrepareConfig::default();
        assert_eq!(cfg.overlap, 64);
        assert_eq!(cfg.schema_version, 1);
        assert_eq!(cfg.raw_model, "okeinla");
        assert!(cfg.keep_orientation);
        assert_eq!(cfg.output, "linear-dng");

        let v = validate_prepare(&cfg, RunPolicy::default()).unwrap();
        assert_eq!(v.raw_model, ModelId::Okeinla);
        assert_eq!(v.overlap, 64);
        assert_eq!(v.output, PrepareOutput::LinearDng);
        assert!(v.keep_orientation);
    }

    #[test]
    fn rejects_bad_schema_version() {
        let cfg = PrepareConfig {
            schema_version: 2,
            ..PrepareConfig::default()
        };
        assert!(matches!(
            validate_prepare(&cfg, RunPolicy::default()),
            Err(CoreError::InvalidConfig(_))
        ));
    }

    #[test]
    fn rejects_unknown_toml_key() {
        let raw = r#"
schema_version = 1
raw_model = "okeinla"
overlap = 64
keep_orientation = true
output = "linear-dng"
extra_field = true
"#;
        assert!(toml::from_str::<PrepareConfig>(raw).is_err());
    }

    #[test]
    fn rejects_invalid_overlap() {
        for bad in [0, 8, 15, 24, 528, 1024] {
            let cfg = PrepareConfig {
                overlap: bad,
                ..PrepareConfig::default()
            };
            assert!(matches!(
                validate_prepare(&cfg, RunPolicy::default()),
                Err(CoreError::InvalidConfig(_))
            ));
        }
    }

    #[test]
    fn accepts_valid_overlap_bounds() {
        for good in [16, 32, 64, 128, 256, 512] {
            let cfg = PrepareConfig {
                overlap: good,
                ..PrepareConfig::default()
            };
            let v = validate_prepare(&cfg, RunPolicy::default()).unwrap();
            assert_eq!(v.overlap, good);
        }
    }

    #[test]
    fn rejects_upscale_and_unknown_models() {
        for bad in ["realplksr_x2", "bsrgan_x2", "realplksr_x4", "unknown"] {
            let cfg = PrepareConfig {
                raw_model: bad.to_owned(),
                ..PrepareConfig::default()
            };
            assert!(matches!(
                validate_prepare(&cfg, RunPolicy::default()),
                Err(CoreError::InvalidConfig(_))
            ));
        }
    }

    #[test]
    fn rejects_keep_orientation_false() {
        let cfg = PrepareConfig {
            keep_orientation: false,
            ..PrepareConfig::default()
        };
        assert!(matches!(
            validate_prepare(&cfg, RunPolicy::default()),
            Err(CoreError::InvalidConfig(_))
        ));
    }

    #[test]
    fn rejects_non_linear_dng_output() {
        let cfg = PrepareConfig {
            output: "tiff".to_owned(),
            ..PrepareConfig::default()
        };
        assert!(matches!(
            validate_prepare(&cfg, RunPolicy::default()),
            Err(CoreError::InvalidConfig(_))
        ));
    }
}
