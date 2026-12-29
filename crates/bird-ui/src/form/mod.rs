//! Pure view models for Finish and Prepare workflow forms, validation, and presets.

pub mod finish_form;
pub mod prepare_form;
pub mod preset_list;

use std::path::PathBuf;

use bird_models::ExecutionProvider;
use serde::{Deserialize, Serialize};

use crate::app::ActiveMode;

/// A validation error attributed to a specific form field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldError {
    /// Machine-readable field identifier (e.g. `"allow_generative"`, `"overlap"`).
    pub field: String,
    /// Human-readable explanation suitable for inline display.
    pub message: String,
}

impl FieldError {
    /// Create a new [`FieldError`].
    pub fn new(field: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            field: field.into(),
            message: message.into(),
        }
    }
}

/// Overall readiness status for a workflow form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FormStatus {
    /// All fields are valid and required paths are present.
    Valid,
    /// One or more fields or path constraints failed validation.
    Invalid(Vec<FieldError>),
    /// Required setup is missing (e.g. no inputs selected).
    NeedsSetup(String),
}

/// Persisted UI convenience preferences.
///
/// Opt-in safety flags (`allow_generative`, `allow_4x`, `overwrite`) are
/// structurally unrepresentable here and `deny_unknown_fields` rejects them
/// if present in JSON.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UiPrefs {
    /// Last output directory chosen by the user.
    pub last_output_dir: Option<PathBuf>,
    /// Last active workflow mode.
    #[serde(with = "active_mode_serde")]
    pub last_mode: ActiveMode,
    /// Preferred ONNX Runtime execution provider.
    #[serde(with = "execution_provider_serde")]
    pub execution_provider: ExecutionProvider,
    /// Last window bounds as `[x, y, width, height]`.
    pub window_bounds: Option<[f32; 4]>,
}

impl Default for UiPrefs {
    fn default() -> Self {
        Self {
            last_output_dir: None,
            last_mode: ActiveMode::Finish,
            execution_provider: ExecutionProvider::Auto,
            window_bounds: None,
        }
    }
}

mod active_mode_serde {
    use serde::{Deserialize, Deserializer, Serializer};

    use crate::app::ActiveMode;

    #[allow(clippy::trivially_copy_pass_by_ref)]
    pub fn serialize<S>(mode: &ActiveMode, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let label = match mode {
            ActiveMode::Prepare => "prepare",
            ActiveMode::Finish => "finish",
        };
        serializer.serialize_str(label)
    }

    pub fn deserialize<'de, D>(deserializer: D) -> Result<ActiveMode, D::Error>
    where
        D: Deserializer<'de>,
    {
        let raw = String::deserialize(deserializer)?;
        match raw.as_str() {
            "prepare" => Ok(ActiveMode::Prepare),
            "finish" => Ok(ActiveMode::Finish),
            other => Err(serde::de::Error::unknown_variant(
                other,
                &["prepare", "finish"],
            )),
        }
    }
}

mod execution_provider_serde {
    use bird_models::ExecutionProvider;
    use serde::{Deserialize, Deserializer, Serializer};

    #[allow(clippy::trivially_copy_pass_by_ref)]
    pub fn serialize<S>(ep: &ExecutionProvider, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let label = match ep {
            ExecutionProvider::Auto => "auto",
            ExecutionProvider::CoreMl => "coreml",
            ExecutionProvider::Cpu => "cpu",
        };
        serializer.serialize_str(label)
    }

    pub fn deserialize<'de, D>(deserializer: D) -> Result<ExecutionProvider, D::Error>
    where
        D: Deserializer<'de>,
    {
        let raw = String::deserialize(deserializer)?;
        match raw.as_str() {
            "auto" => Ok(ExecutionProvider::Auto),
            "coreml" => Ok(ExecutionProvider::CoreMl),
            "cpu" => Ok(ExecutionProvider::Cpu),
            other => Err(serde::de::Error::unknown_variant(
                other,
                &["auto", "coreml", "cpu"],
            )),
        }
    }
}
