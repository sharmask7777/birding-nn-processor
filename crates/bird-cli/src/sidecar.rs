//! Sanitized `.birdproc.json` sidecar schema and atomic writer.

use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};

use bird_core::{
    FINISH_SCHEMA_VERSION, FinishConfig, PREPARE_SCHEMA_VERSION, PrepareConfig, RunPolicy,
};
use bird_models::ExecutionProvider;
use serde::{Deserialize, Serialize};
use tempfile::NamedTempFile;

use crate::exit::CliError;

/// Model provenance recorded in a sidecar.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct SidecarModel {
    pub(crate) id: String,
    pub(crate) sha256: String,
}

/// Policy flags recorded in a sidecar (never restored on replay).
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub(crate) struct SidecarPolicy {
    pub(crate) allow_generative: bool,
    pub(crate) allow_4x: bool,
    pub(crate) overwrite: bool,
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

/// Sanitized provenance sidecar written beside each output image.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Sidecar {
    pub(crate) schema_version: u32,
    pub(crate) workflow: String,
    pub(crate) engine_version: String,
    pub(crate) input_name: String,
    pub(crate) output_name: String,
    pub(crate) input_sha256: String,
    pub(crate) output_sha256: String,
    pub(crate) mask_name: Option<String>,
    pub(crate) mask_sha256: Option<String>,
    pub(crate) model: SidecarModel,
    pub(crate) resolved_config: FinishConfig,
    pub(crate) policy: SidecarPolicy,
    pub(crate) execution_provider: String,
    pub(crate) input_dims: [u32; 2],
    pub(crate) output_dims: [u32; 2],
    pub(crate) metadata_preserved: bool,
    pub(crate) ai_enhanced: bool,
    pub(crate) warnings: Vec<String>,
    pub(crate) elapsed_ms: u64,
}

/// Strips any directory components from `path`, returning just the filename.
pub(crate) fn basename_string(path: &Path) -> String {
    path.file_name().map_or_else(
        || path.to_string_lossy().into_owned(),
        |n| n.to_string_lossy().into_owned(),
    )
}

/// Returns a copy of `cfg` safe to serialize in a sidecar (no absolute user paths).
pub(crate) fn sanitize_config(cfg: &FinishConfig) -> FinishConfig {
    cfg.clone()
}

/// Returns the sidecar path `<output>.birdproc.json`.
pub(crate) fn sidecar_path_for(output: &Path) -> PathBuf {
    let mut os = output.as_os_str().to_os_string();
    os.push(".birdproc.json");
    PathBuf::from(os)
}

/// Formats an [`ExecutionProvider`] for sidecar/JSON output.
pub(crate) const fn ep_str(ep: ExecutionProvider) -> &'static str {
    match ep {
        ExecutionProvider::Auto => "auto",
        ExecutionProvider::CoreMl => "coreml",
        ExecutionProvider::Cpu => "cpu",
    }
}

/// Builds a sanitized [`Sidecar`] for a completed Finish run.
#[allow(clippy::too_many_arguments)]
pub(crate) fn build_finish_sidecar(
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

/// Sanitized provenance sidecar written beside each Prepare output DNG.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct PrepareSidecar {
    pub(crate) schema_version: u32,
    pub(crate) workflow: String,
    pub(crate) engine_version: String,
    pub(crate) input_name: String,
    pub(crate) output_name: String,
    pub(crate) input_sha256: String,
    pub(crate) output_sha256: String,
    pub(crate) model: SidecarModel,
    pub(crate) resolved_config: PrepareConfig,
    pub(crate) policy: SidecarPolicy,
    pub(crate) execution_provider: String,
    pub(crate) input_dims: [u32; 2],
    pub(crate) output_dims: [u32; 2],
    pub(crate) ai_enhanced: bool,
    pub(crate) warnings: Vec<String>,
    pub(crate) elapsed_ms: u64,
}

/// Builds a sanitized [`PrepareSidecar`] for a completed Prepare run.
#[allow(clippy::too_many_arguments)]
pub(crate) fn build_prepare_sidecar(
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
pub(crate) fn write_sidecar_atomic<T: Serialize>(
    path: &Path,
    sidecar: &T,
    overwrite: bool,
) -> Result<(), CliError> {
    let bytes = serde_json::to_vec_pretty(sidecar)
        .map_err(|e| CliError::io(format!("failed to serialize sidecar JSON: {e}")))?;

    let parent = match path.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    };

    let mut tmp = NamedTempFile::new_in(parent).map_err(|e| {
        CliError::io(format!(
            "SidecarFailed: could not create temp file for {}: {e}",
            path.display()
        ))
    })?;
    tmp.as_file_mut()
        .write_all(&bytes)
        .and_then(|()| tmp.as_file_mut().write_all(b"\n"))
        .and_then(|()| tmp.as_file_mut().sync_all())
        .map_err(|e| {
            CliError::io(format!(
                "SidecarFailed: could not write {}: {e}",
                path.display()
            ))
        })?;

    if overwrite {
        tmp.persist(path).map_err(|e| {
            CliError::io(format!(
                "SidecarFailed: could not commit {}: {}",
                path.display(),
                e.error
            ))
        })?;
    } else {
        tmp.persist_noclobber(path).map_err(|e| {
            CliError::io(format!(
                "SidecarFailed: could not commit {}: {}",
                path.display(),
                e.error
            ))
        })?;
    }

    if let Ok(dir) = File::open(parent) {
        let _ = dir.sync_all();
    }

    Ok(())
}
