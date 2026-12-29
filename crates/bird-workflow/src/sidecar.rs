//! Sanitized `.birdproc.json` sidecar schema, reader, and atomic writer.

use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

use bird_core::{
    FINISH_SCHEMA_VERSION, FinishConfig, PREPARE_SCHEMA_VERSION, PrepareConfig, RunPolicy,
};
use bird_models::ExecutionProvider;
use serde::{Deserialize, Serialize};
use tempfile::NamedTempFile;

use crate::error::JobError;

/// Model provenance recorded in a sidecar.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SidecarModel {
    /// Canonical model ID string.
    pub id: String,
    /// Lowercase hex SHA-256 of the model file.
    pub sha256: String,
}

/// Policy flags recorded in a sidecar (never restored on replay).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SidecarPolicy {
    /// Whether generative Rescue mode was opted into.
    pub allow_generative: bool,
    /// Whether 4× upscaling was opted into.
    pub allow_4x: bool,
    /// Whether overwriting an existing output was permitted.
    pub overwrite: bool,
}

impl From<RunPolicy> for SidecarPolicy {
    fn from(p: RunPolicy) -> Self {
        Self {
            allow_generative: p.allow_generative,
            allow_4x: p.allow_4x,
            overwrite: p.overwrite,
        }
    }
}

/// Sanitized provenance sidecar written beside each Finish output image.
///
/// Deserialization is permissive at the envelope level so future fields do not
/// break provenance display in older UIs.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Sidecar {
    /// Sidecar schema version.
    pub schema_version: u32,
    /// Workflow name (`"finish"` or `"prepare"`).
    pub workflow: String,
    /// Engine version string.
    pub engine_version: String,
    /// Basename of the input file (no absolute directory path).
    pub input_name: String,
    /// Basename of the output file.
    pub output_name: String,
    /// SHA-256 hex digest of the input file.
    pub input_sha256: String,
    /// SHA-256 hex digest of the output file.
    pub output_sha256: String,
    /// Optional basename of the mask file.
    #[serde(default)]
    pub mask_name: Option<String>,
    /// Optional SHA-256 hex digest of the mask file.
    #[serde(default)]
    pub mask_sha256: Option<String>,
    /// Model provenance.
    pub model: SidecarModel,
    /// Sanitized resolved Finish configuration.
    pub resolved_config: FinishConfig,
    /// Policy flags used for the run (never restored on replay).
    pub policy: SidecarPolicy,
    /// Actual execution provider used.
    pub execution_provider: String,
    /// Input dimensions `[width, height]`.
    pub input_dims: [u32; 2],
    /// Output dimensions `[width, height]`.
    pub output_dims: [u32; 2],
    /// Whether source image metadata (EXIF/ICC) was preserved.
    #[serde(default)]
    pub metadata_preserved: bool,
    /// Whether the output is AI-enhanced.
    pub ai_enhanced: bool,
    /// Non-fatal warnings recorded during the run.
    #[serde(default)]
    pub warnings: Vec<String>,
    /// Elapsed wall-clock time in milliseconds.
    pub elapsed_ms: u64,
}

impl Sidecar {
    /// Reads a `.birdproc.json` sidecar from `path` using a permissive envelope
    /// suitable for provenance display.
    ///
    /// # Errors
    /// Returns [`JobError::Io`] if the file cannot be read, or
    /// [`JobError::Usage`] if the JSON cannot be parsed.
    pub fn read_from(path: &Path) -> Result<Self, JobError> {
        let text = fs::read_to_string(path)
            .map_err(|e| JobError::Io(format!("failed to read sidecar {}: {e}", path.display())))?;
        serde_json::from_str::<Self>(&text)
            .map_err(|e| JobError::Usage(format!("invalid sidecar JSON {}: {e}", path.display())))
    }
}

/// Sanitized provenance sidecar written beside each Prepare output DNG.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PrepareSidecar {
    /// Sidecar schema version.
    pub schema_version: u32,
    /// Workflow name (`"prepare"`).
    pub workflow: String,
    /// Engine version string.
    pub engine_version: String,
    /// Basename of the input file.
    pub input_name: String,
    /// Basename of the output file.
    pub output_name: String,
    /// SHA-256 hex digest of the input file.
    pub input_sha256: String,
    /// SHA-256 hex digest of the output file.
    pub output_sha256: String,
    /// Model provenance.
    pub model: SidecarModel,
    /// Sanitized resolved Prepare configuration.
    pub resolved_config: PrepareConfig,
    /// Policy flags used for the run.
    pub policy: SidecarPolicy,
    /// Actual execution provider used.
    pub execution_provider: String,
    /// Input dimensions `[width, height]`.
    pub input_dims: [u32; 2],
    /// Output dimensions `[width, height]`.
    pub output_dims: [u32; 2],
    /// Whether the output is AI-enhanced.
    pub ai_enhanced: bool,
    /// Non-fatal warnings recorded during the run.
    #[serde(default)]
    pub warnings: Vec<String>,
    /// Elapsed wall-clock time in milliseconds.
    pub elapsed_ms: u64,
}

/// Replayable Finish recipe loaded from a previous `.birdproc.json` sidecar.
///
/// Opt-in safety flags (`allow_generative`, `allow_4x`, `overwrite`) are
/// intentionally absent so they can never be restored from a sidecar.
#[derive(Debug, Clone)]
pub struct LoadedRecipe {
    /// Sanitized `FinishConfig` extracted from the sidecar.
    pub config: FinishConfig,
    /// Optional mask basename recorded in the sidecar.
    pub mask_name: Option<String>,
}

/// Partial sidecar reader envelope: tolerates unknown future top-level fields,
/// while strictly validating `resolved_config` via `FinishConfig` (`deny_unknown_fields`).
#[derive(Debug, Deserialize)]
struct SidecarReplayEnvelope {
    schema_version: u32,
    workflow: String,
    #[serde(default)]
    mask_name: Option<String>,
    resolved_config: FinishConfig,
}

/// Loads a replayable Finish recipe from a previous `.birdproc.json` sidecar.
///
/// Validates `schema_version == FINISH_SCHEMA_VERSION` and `workflow == "finish"`.
/// Never restores `allow_generative`, `allow_4x`, or `overwrite`.
///
/// # Errors
/// Returns [`JobError::Usage`] if the file cannot be read, parsed, or has an
/// incompatible schema version or workflow.
pub fn load_recipe_from_sidecar(path: &Path) -> Result<LoadedRecipe, JobError> {
    let text = fs::read_to_string(path)
        .map_err(|e| JobError::Usage(format!("failed to read sidecar {}: {e}", path.display())))?;
    let env: SidecarReplayEnvelope = serde_json::from_str(&text)
        .map_err(|e| JobError::Usage(format!("invalid sidecar JSON {}: {e}", path.display())))?;

    if env.schema_version != FINISH_SCHEMA_VERSION {
        return Err(JobError::Usage(format!(
            "unsupported sidecar schema_version {} (expected {FINISH_SCHEMA_VERSION})",
            env.schema_version
        )));
    }
    if env.workflow != "finish" {
        return Err(JobError::Usage(format!(
            "sidecar workflow '{}' does not match 'finish'",
            env.workflow
        )));
    }

    Ok(LoadedRecipe {
        config: env.resolved_config,
        mask_name: env.mask_name,
    })
}

/// Strips any directory components from `path`, returning just the filename.
pub fn basename_string(path: &Path) -> String {
    path.file_name().map_or_else(
        || path.to_string_lossy().into_owned(),
        |n| n.to_string_lossy().into_owned(),
    )
}

/// Returns a copy of `cfg` safe to serialize in a sidecar (no absolute user paths).
pub fn sanitize_config(cfg: &FinishConfig) -> FinishConfig {
    cfg.clone()
}

/// Returns the sidecar path `<output>.birdproc.json`.
pub fn sidecar_path_for(output: &Path) -> PathBuf {
    let mut os = output.as_os_str().to_os_string();
    os.push(".birdproc.json");
    PathBuf::from(os)
}

/// Formats an [`ExecutionProvider`] for sidecar/JSON output.
pub const fn ep_str(ep: ExecutionProvider) -> &'static str {
    match ep {
        ExecutionProvider::Auto => "auto",
        ExecutionProvider::CoreMl => "coreml",
        ExecutionProvider::Cpu => "cpu",
    }
}

/// Builds a sanitized [`Sidecar`] for a completed Finish run.
#[allow(clippy::too_many_arguments)]
pub fn build_finish_sidecar(
    input_path: &Path,
    output_path: &Path,
    input_sha256: String,
    output_sha256: String,
    mask_path: Option<&Path>,
    mask_sha256: Option<String>,
    model_id: &str,
    model_sha256: String,
    config: &FinishConfig,
    policy: RunPolicy,
    actual_ep: ExecutionProvider,
    input_dims: [u32; 2],
    output_dims: [u32; 2],
    metadata_preserved: bool,
    warnings: Vec<String>,
    elapsed_ms: u64,
) -> Sidecar {
    Sidecar {
        schema_version: FINISH_SCHEMA_VERSION,
        workflow: "finish".to_string(),
        engine_version: env!("CARGO_PKG_VERSION").to_string(),
        input_name: basename_string(input_path),
        output_name: basename_string(output_path),
        input_sha256,
        output_sha256,
        mask_name: mask_path.map(basename_string),
        mask_sha256,
        model: SidecarModel {
            id: model_id.to_string(),
            sha256: model_sha256,
        },
        resolved_config: sanitize_config(config),
        policy: policy.into(),
        execution_provider: ep_str(actual_ep).to_string(),
        input_dims,
        output_dims,
        metadata_preserved,
        ai_enhanced: true,
        warnings,
        elapsed_ms,
    }
}

/// Builds a sanitized [`PrepareSidecar`] for a completed Prepare run.
#[allow(clippy::too_many_arguments)]
pub fn build_prepare_sidecar(
    input_path: &Path,
    output_path: &Path,
    input_sha256: String,
    output_sha256: String,
    model_id: &str,
    model_sha256: String,
    config: &PrepareConfig,
    policy: RunPolicy,
    actual_ep: ExecutionProvider,
    input_dims: [u32; 2],
    output_dims: [u32; 2],
    warnings: Vec<String>,
    elapsed_ms: u64,
) -> PrepareSidecar {
    PrepareSidecar {
        schema_version: PREPARE_SCHEMA_VERSION,
        workflow: "prepare".to_string(),
        engine_version: env!("CARGO_PKG_VERSION").to_string(),
        input_name: basename_string(input_path),
        output_name: basename_string(output_path),
        input_sha256,
        output_sha256,
        model: SidecarModel {
            id: model_id.to_string(),
            sha256: model_sha256,
        },
        resolved_config: config.clone(),
        policy: policy.into(),
        execution_provider: ep_str(actual_ep).to_string(),
        input_dims,
        output_dims,
        ai_enhanced: true,
        warnings,
        elapsed_ms,
    }
}

/// Atomically writes `sidecar` to `path` respecting `overwrite`.
///
/// # Errors
/// Returns [`JobError::SidecarFailed`] if writing or committing the sidecar fails,
/// or [`JobError::Io`] if serialization fails.
pub fn write_sidecar_atomic<T: Serialize>(
    path: &Path,
    output_path: &Path,
    sidecar: &T,
    overwrite: bool,
) -> Result<(), JobError> {
    let bytes = serde_json::to_vec_pretty(sidecar)
        .map_err(|e| JobError::Io(format!("failed to serialize sidecar JSON: {e}")))?;

    let parent = match path.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    };

    let mut tmp = NamedTempFile::new_in(parent).map_err(|e| JobError::SidecarFailed {
        output_path: output_path.to_path_buf(),
        message: format!("could not create temp file for {}: {e}", path.display()),
    })?;
    tmp.as_file_mut()
        .write_all(&bytes)
        .and_then(|()| tmp.as_file_mut().write_all(b"\n"))
        .and_then(|()| tmp.as_file_mut().sync_all())
        .map_err(|e| JobError::SidecarFailed {
            output_path: output_path.to_path_buf(),
            message: format!("could not write {}: {e}", path.display()),
        })?;

    if overwrite {
        tmp.persist(path).map_err(|e| JobError::SidecarFailed {
            output_path: output_path.to_path_buf(),
            message: format!("could not commit {}: {}", path.display(), e.error),
        })?;
    } else {
        tmp.persist_noclobber(path)
            .map_err(|e| JobError::SidecarFailed {
                output_path: output_path.to_path_buf(),
                message: format!("could not commit {}: {}", path.display(), e.error),
            })?;
    }

    if let Ok(dir) = File::open(parent) {
        let _ = dir.sync_all();
    }

    Ok(())
}
