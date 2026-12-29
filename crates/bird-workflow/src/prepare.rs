//! Prepare workflow preset resolution, estimation, and execution.

use std::fs;
use std::path::Path;
use std::time::Instant;

use bird_core::{CancelToken, MAX_SOURCE_PIXELS, PrepareConfig, validate_prepare};
use bird_io::{preflight_output, resolve_output_path};
use bird_models::{ExecutionProvider, ModelStore, model_spec};
use bird_pipeline::prepare_cr3;

use crate::error::JobError;
use crate::finish::{map_io_error, map_pipeline_error, model_id_str};
use crate::models::{resolve_model_dir, user_presets_dir};
use crate::request::{
    BuiltinPreset, JobEstimate, JobKind, JobOutcome, JobProgress, PrepareOverrides, PrepareRequest,
    PresetRef, Stage,
};
use crate::sidecar::{build_prepare_sidecar, sidecar_path_for, write_sidecar_atomic};

const BUILTIN_R7_NATURAL: &str = include_str!("../../../presets/prepare/r7-natural.toml");

/// Derives `<stem>.linear.dng` from an input `.CR3` path.
///
/// # Errors
/// Returns [`JobError::Usage`] if the input has no valid file stem.
pub fn derived_dng_name(input: &Path) -> Result<String, JobError> {
    let stem = input.file_stem().and_then(|s| s.to_str()).ok_or_else(|| {
        JobError::Usage(format!(
            "input path has no valid file stem: {}",
            input.display()
        ))
    })?;
    Ok(format!("{stem}.linear.dng"))
}

/// Loads a [`PrepareConfig`] from a TOML file.
///
/// # Errors
/// Returns [`JobError::Usage`] if the file cannot be read or is invalid TOML.
pub fn load_prepare_preset_file(path: &Path) -> Result<PrepareConfig, JobError> {
    let text = fs::read_to_string(path).map_err(|e| {
        JobError::Usage(format!(
            "failed to read prepare preset {}: {e}",
            path.display()
        ))
    })?;
    toml::from_str::<PrepareConfig>(&text).map_err(|e| {
        JobError::Usage(format!(
            "invalid prepare preset TOML {}: {e}",
            path.display()
        ))
    })
}

/// Loads a built-in Prepare preset by name.
///
/// # Errors
/// Returns [`JobError::Usage`] if the preset name is unknown or fails to parse.
pub fn builtin_prepare_preset(name: &str) -> Result<PrepareConfig, JobError> {
    match name {
        "r7-natural" => toml::from_str::<PrepareConfig>(BUILTIN_R7_NATURAL)
            .map_err(|e| JobError::Usage(format!("invalid built-in r7-natural preset: {e}"))),
        other => Err(JobError::Usage(format!("unknown prepare preset '{other}'"))),
    }
}

/// Resolves a [`PrepareConfig`] using precedence:
/// built-in `r7-natural` -> `preset_ref` -> `preset_file` -> `overrides`.
///
/// # Errors
/// Returns [`JobError::Usage`] if a referenced preset cannot be loaded or parsed.
pub fn resolve_prepare_config(
    preset_ref: Option<&PresetRef>,
    preset_file: Option<&Path>,
    overrides: &PrepareOverrides,
) -> Result<PrepareConfig, JobError> {
    let mut cfg = if let Some(path) = preset_file {
        load_prepare_preset_file(path)?
    } else if let Some(pref) = preset_ref {
        match pref {
            PresetRef::Builtin(BuiltinPreset::R7Natural) => {
                builtin_prepare_preset(BuiltinPreset::R7Natural.as_str())?
            }
            PresetRef::Builtin(other) => {
                return Err(JobError::Usage(format!(
                    "preset '{}' is not a prepare preset",
                    other.as_str()
                )));
            }
            PresetRef::User(name) => {
                if let Ok(dir) = user_presets_dir(JobKind::Prepare) {
                    let user_path = dir.join(format!("{name}.toml"));
                    if user_path.exists() {
                        load_prepare_preset_file(&user_path)?
                    } else {
                        builtin_prepare_preset(name)?
                    }
                } else {
                    builtin_prepare_preset(name)?
                }
            }
        }
    } else {
        builtin_prepare_preset(BuiltinPreset::R7Natural.as_str())?
    };

    if let Some(ov) = overrides.overlap {
        cfg.overlap = ov;
    }
    if let Some(keep) = overrides.keep_orientation {
        cfg.keep_orientation = keep;
    }

    Ok(cfg)
}

/// Returns a conservative pre-run estimate for a Prepare request.
///
/// RAW CR3 decoding does not happen during estimation; dimensions are reported
/// as `[0, 0]` and bytes are estimated from `MAX_SOURCE_PIXELS`.
///
/// # Errors
/// Returns [`JobError`] if config resolution or validation fails.
pub fn estimate_prepare(req: &PrepareRequest) -> Result<JobEstimate, JobError> {
    let cfg = resolve_prepare_config(
        req.preset_ref.as_ref(),
        req.preset_file.as_deref(),
        &req.overrides,
    )?;
    validate_prepare(&cfg, req.policy).map_err(|e| JobError::Config(e.to_string()))?;
    Ok(JobEstimate {
        input_dims: [0, 0],
        output_dims: [0, 0],
        output_mp: 0.0,
        tile_count: 0,
        estimated_output_bytes: MAX_SOURCE_PIXELS.saturating_mul(6),
    })
}

/// Executes a single Prepare job (`.CR3` -> `.linear.dng` + `.birdproc.json`).
///
/// # Errors
/// Returns [`JobError`] if validation, I/O, model loading, inference,
/// cancellation, or sidecar writing fails.
pub fn run_prepare(
    req: &PrepareRequest,
    cancel: &CancelToken,
    progress: &mut dyn FnMut(JobProgress),
) -> Result<JobOutcome, JobError> {
    let start = Instant::now();
    let emit = |p: &mut dyn FnMut(JobProgress), stage: Stage, done: u32, total: u32| {
        p(JobProgress {
            job: JobKind::Prepare,
            stage,
            done,
            total,
        });
    };

    if cancel.is_cancelled() {
        return Err(JobError::Cancelled);
    }

    emit(progress, Stage::Validating, 0, 0);
    let cfg = resolve_prepare_config(
        req.preset_ref.as_ref(),
        req.preset_file.as_deref(),
        &req.overrides,
    )?;
    let validated =
        validate_prepare(&cfg, req.policy).map_err(|e| JobError::Config(e.to_string()))?;

    let out_name = derived_dng_name(&req.input)?;
    let output_path = req.output_dir.join(out_name);
    let resolved_out = resolve_output_path(&req.input, &output_path, req.policy.overwrite)
        .map_err(map_io_error)?;
    let sidecar_path = sidecar_path_for(&resolved_out);

    let estimated_bytes = MAX_SOURCE_PIXELS.saturating_mul(6);
    if !req.output_dir.exists() {
        fs::create_dir_all(&req.output_dir).map_err(|e| {
            JobError::Io(format!(
                "could not create output directory {}: {e}",
                req.output_dir.display()
            ))
        })?;
    }
    let dest_dir = match resolved_out.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    };
    preflight_output(dest_dir, estimated_bytes, req.policy.overwrite, true)
        .map_err(map_io_error)?;

    if cancel.is_cancelled() {
        return Err(JobError::Cancelled);
    }

    emit(progress, Stage::Model, 0, 0);
    let model_dir = resolve_model_dir(req.model_dir.as_deref())?;
    let store = ModelStore::new(model_dir);

    emit(progress, Stage::Decoding, 0, 0);
    let mut on_tile = |done: u32, total: u32| {
        emit(progress, Stage::Denoising, done, total);
    };
    let report = prepare_cr3(
        &req.input,
        &resolved_out,
        &cfg,
        req.policy,
        &store,
        req.execution_provider,
        cancel,
        &mut on_tile,
    )
    .map_err(map_pipeline_error)?;

    if cancel.is_cancelled() {
        return Err(JobError::Cancelled);
    }

    let mut warnings = report.warnings;
    if req.execution_provider == ExecutionProvider::Auto
        && report.execution_provider == ExecutionProvider::Cpu
    {
        warnings.push(
            "CoreML unavailable; fell back to CPU execution provider (processing will be slower)"
                .to_string(),
        );
    }

    emit(progress, Stage::Writing, 0, 0);
    let spec = model_spec(validated.raw_model);
    let elapsed_ms = u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX);
    let sidecar = build_prepare_sidecar(
        &req.input,
        &resolved_out,
        report.input_sha256,
        report.output_sha256,
        model_id_str(report.model_id),
        spec.sha256.to_string(),
        &cfg,
        req.policy,
        report.execution_provider,
        [report.input_dims.width(), report.input_dims.height()],
        [report.output_dims.width(), report.output_dims.height()],
        warnings.clone(),
        elapsed_ms,
    );

    write_sidecar_atomic(&sidecar_path, &resolved_out, &sidecar, req.policy.overwrite)?;

    Ok(JobOutcome {
        preview_source: None,
        output_path: resolved_out,
        sidecar_path,
        warnings,
    })
}
