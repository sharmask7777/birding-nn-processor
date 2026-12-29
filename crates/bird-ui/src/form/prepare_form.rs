//! Pure view model for the Prepare workflow form.

use std::path::PathBuf;

use bird_core::{PrepareConfig, RunPolicy, validate_prepare};
use bird_models::ExecutionProvider;

use super::{FieldError, FormStatus};

/// Editable state for the Prepare workflow form.
///
/// `keep_orientation = true` and `output = "linear-dng"` are fixed read-only
/// fields in v1.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrepareForm {
    /// Selected input RAW CR3 files.
    pub inputs: Vec<PathBuf>,
    /// Output directory for `.linear.dng` files.
    pub output_dir: Option<PathBuf>,
    /// Currently selected preset name, if any.
    pub preset_ref: Option<String>,
    /// Tile overlap in pixels (raw text).
    pub overlap_text: String,
    /// Explicit opt-in to overwrite an existing output file. Never saved in presets.
    pub overwrite: bool,
    /// Preferred execution provider.
    pub ep: ExecutionProvider,
}

impl Default for PrepareForm {
    fn default() -> Self {
        let cfg = PrepareConfig::default();
        Self {
            inputs: Vec::new(),
            output_dir: None,
            preset_ref: Some("r7-natural".to_string()),
            overlap_text: cfg.overlap.to_string(),
            overwrite: false,
            ep: ExecutionProvider::Auto,
        }
    }
}

impl PrepareForm {
    /// Apply a loaded [`PrepareConfig`] preset without ever enabling `overwrite`.
    pub fn apply_preset(&mut self, name: impl Into<String>, cfg: &PrepareConfig) {
        self.preset_ref = Some(name.into());
        self.overlap_text = cfg.overlap.to_string();
        self.overwrite = false;
    }

    /// Parse and validate all form fields using `bird_core::validate_prepare`.
    ///
    /// # Errors
    /// Returns collected [`FieldError`]s if overlap is unparseable or violates policy.
    pub fn validate_fields(&self) -> Result<(PrepareConfig, RunPolicy), Vec<FieldError>> {
        let mut errors = Vec::new();
        let Ok(overlap) = self.overlap_text.trim().parse::<u32>() else {
            errors.push(FieldError::new(
                "overlap",
                format!("invalid integer: '{}'", self.overlap_text),
            ));
            return Err(errors);
        };

        let cfg = PrepareConfig {
            overlap,
            ..PrepareConfig::default()
        };
        let policy = RunPolicy {
            allow_generative: false,
            allow_4x: false,
            overwrite: self.overwrite,
        };

        if let Err(err) = validate_prepare(&cfg, policy) {
            errors.push(FieldError::new("overlap", err.to_string()));
            return Err(errors);
        }

        Ok((cfg, policy))
    }

    /// Compute the overall readiness status for this form.
    pub fn form_status(&self) -> FormStatus {
        if self.inputs.is_empty() {
            return FormStatus::NeedsSetup("Select at least one input CR3 file".to_string());
        }
        if self.output_dir.is_none() {
            return FormStatus::NeedsSetup("Select an output directory".to_string());
        }
        match self.validate_fields() {
            Ok(_) => FormStatus::Valid,
            Err(errors) => FormStatus::Invalid(errors),
        }
    }
}

#[cfg(test)]
#[allow(clippy::field_reassign_with_default)]
mod tests {
    use super::*;

    #[test]
    fn default_prepare_form_needs_setup_but_fields_are_valid() {
        let f = PrepareForm::default();
        assert!(f.validate_fields().is_ok());
        assert!(matches!(f.form_status(), FormStatus::NeedsSetup(_)));
    }

    #[test]
    fn overlap_not_multiple_of_eight_is_invalid() {
        let mut f = PrepareForm::default();
        f.overlap_text = "12".into();
        let errors = f.validate_fields().unwrap_err();
        assert!(errors.iter().any(|e| e.field == "overlap"));
    }

    #[test]
    fn non_numeric_overlap_is_field_error() {
        let mut f = PrepareForm::default();
        f.overlap_text = "abc".into();
        let errors = f.validate_fields().unwrap_err();
        assert!(errors.iter().any(|e| e.field == "overlap"));
    }
}
