//! Finish workflow preset resolution, estimation, and execution.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use bird_core::{
    CancelToken, FinishConfig, ImageDims, MAX_SOURCE_PIXELS, Mode, ModelId, OutputFormat,
    UpscaleModel, tile_spans, validate_finish, validate_finish_fields,
};
use bird_io::{
    IoError, IoLimits, is_jpeg_path, preflight_output, read_finish_dims, read_finish_input,
    read_mask, resolve_output_path, tiff_compression_supported, write_jpeg_rgb8_atomic,
    write_tiff_rgb16_atomic,
};
use bird_models::{ExecutionProvider, ModelSession, ModelStore, model_spec};
use bird_pipeline::{PipelineError, PipelineProgress, PipelineStage, TileUpscaler, finish_image};
use serde::Serialize;

use crate::error::JobError;
use crate::models::{resolve_model_dir, user_presets_dir};
use crate::request::{
    BuiltinPreset, FinishOverrides, FinishRequest, JobEstimate, JobKind, JobOutcome, JobProgress,
    PresetRef, Stage, derive_finish_output_path,
};
use crate::sidecar::{build_finish_sidecar, sidecar_path_for, write_sidecar_atomic};

/// Summary of a preset for `presets list`.
#[derive(Debug, Clone, Serialize)]
pub struct PresetSummary {
    /// Preset stem name.
    pub name: String,
    /// Workflow name (`"finish"` or `"prepare"`).
    pub workflow: String,
    /// Source (`"builtin"` or `"user"`).
    pub source: String,
}

/// Returns a built-in Finish preset by canonical name, if it exists.
pub fn builtin_finish_preset(name: &str) -> Option<FinishConfig> {
    match name {
        "faithful" => Some(FinishConfig::faithful()),
        "rescue" => Some(FinishConfig {
            mode: Mode::Rescue,
            upscale_model: UpscaleModel::BsrGanX2,
            ..FinishConfig::faithful()
        }),
        _ => None,
    }
}

/// Lists all available presets for `kind`.
pub fn list_presets(kind: JobKind) -> Vec<PresetSummary> {
    let mut out = Vec::new();
    match kind {
        JobKind::Finish => {
            for name in ["faithful", "rescue"] {
                out.push(PresetSummary {
                    name: name.to_string(),
                    workflow: "finish".to_string(),
                    source: "builtin".to_string(),
                });
            }
        }
        JobKind::Prepare => {
            out.push(PresetSummary {
                name: BuiltinPreset::R7Natural.as_str().to_string(),
                workflow: "prepare".to_string(),
                source: "builtin".to_string(),
            });
        }
    }

    if let Ok(dir) = user_presets_dir(kind)
        && let Ok(entries) = fs::read_dir(&dir)
    {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) == Some("toml")
                && let Some(stem) = path.file_stem().and_then(|s| s.to_str())
            {
                out.push(PresetSummary {
                    name: stem.to_string(),
                    workflow: kind.as_str().to_string(),
                    source: "user".to_string(),
                });
            }
        }
    }

    out
}

/// Loads a Finish preset by name. User presets in `<data-dir>/presets/finish`
/// take precedence over built-ins and return a shadowing notice if so.
///
/// # Errors
/// Returns [`JobError::Usage`] if the preset does not exist or cannot be parsed.
pub fn load_finish_preset_by_name(name: &str) -> Result<(FinishConfig, Option<String>), JobError> {
    if let Ok(dir) = user_presets_dir(JobKind::Finish) {
        let user_path = dir.join(format!("{name}.toml"));
        if user_path.exists() {
            let cfg = load_finish_preset_file(&user_path)?;
            let notice = if builtin_finish_preset(name).is_some() {
                Some(format!(
                    "user preset '{name}' at {} shadows built-in preset",
                    user_path.display()
                ))
            } else {
                None
            };
            return Ok((cfg, notice));
        }
    }

    builtin_finish_preset(name)
        .map(|cfg| (cfg, None))
        .ok_or_else(|| JobError::Usage(format!("unknown finish preset '{name}'")))
}

/// Loads a complete [`FinishConfig`] from a TOML file.
///
/// # Errors
/// Returns [`JobError::Usage`] if the file cannot be read or is invalid TOML.
pub fn load_finish_preset_file(path: &Path) -> Result<FinishConfig, JobError> {
    let text = fs::read_to_string(path).map_err(|e| {
        JobError::Usage(format!(
            "failed to read preset file {}: {e}",
            path.display()
        ))
    })?;
    toml::from_str::<FinishConfig>(&text)
        .map_err(|e| JobError::Usage(format!("invalid preset TOML {}: {e}", path.display())))
}

/// Maps a [`UpscaleModel`] to its corresponding [`ModelId`].
pub const fn model_id_for_upscale(model: UpscaleModel) -> ModelId {
    match model {
        UpscaleModel::RealPlkSrX2 => ModelId::RealPlkSrX2,
        UpscaleModel::RealPlkSrX4 => ModelId::RealPlkSrX4,
        UpscaleModel::BsrGanX2 => ModelId::BsrGanX2,
        UpscaleModel::BsrGanX4 => ModelId::BsrGanX4,
    }
}

/// Canonical string identifier for a [`ModelId`].
pub const fn model_id_str(id: ModelId) -> &'static str {
    match id {
        ModelId::Okeinla => "okeinla",
        ModelId::RealPlkSrX2 => "realplksr_x2",
        ModelId::RealPlkSrX4 => "realplksr_x4",
        ModelId::BsrGanX2 => "bsrgan_x2",
        ModelId::BsrGanX4 => "bsrgan_x4",
    }
}

/// Maps a [`UpscaleModel`] to its canonical [`Mode`].
pub const fn model_mode(model: UpscaleModel) -> Mode {
    match model {
        UpscaleModel::RealPlkSrX2 | UpscaleModel::RealPlkSrX4 => Mode::Faithful,
        UpscaleModel::BsrGanX2 | UpscaleModel::BsrGanX4 => Mode::Rescue,
    }
}

/// Resolves a [`FinishConfig`] using precedence:
/// built-in `faithful` -> `preset_ref` -> `preset_file` -> `overrides`.
///
/// Also returns an optional shadowing notice when a user preset overrides a built-in.
///
/// # Errors
/// Returns [`JobError::Usage`] if a referenced preset cannot be loaded or parsed.
pub fn resolve_finish_config(
    preset_ref: Option<&PresetRef>,
    preset_file: Option<&Path>,
    overrides: &FinishOverrides,
) -> Result<(FinishConfig, Option<String>), JobError> {
    let (mut cfg, notice) = if let Some(path) = preset_file {
        (load_finish_preset_file(path)?, None)
    } else if let Some(pref) = preset_ref {
        match pref {
            PresetRef::Builtin(b) => (
                builtin_finish_preset(b.as_str()).ok_or_else(|| {
                    JobError::Usage(format!("preset '{}' is not a finish preset", b.as_str()))
                })?,
                None,
            ),
            PresetRef::User(name) => load_finish_preset_by_name(name)?,
        }
    } else {
        (FinishConfig::faithful(), None)
    };

    if let Some(m) = overrides.mode {
        cfg.mode = m;
    }
    if let Some(model) = overrides.model {
        cfg.upscale_model = model;
        if overrides.mode.is_none() {
            cfg.mode = model_mode(model);
        }
    }
    if let Some(ov) = overrides.overlap {
        cfg.overlap = ov;
    }
    if let Some(a) = overrides.detail_amount {
        cfg.detail.amount = a;
    }
    if let Some(r) = overrides.detail_radius_centipx {
        cfg.detail.radius_centipx = r;
    }
    if let Some(t) = overrides.detail_threshold {
        cfg.detail.threshold = t;
    }
    if let Some(crop) = overrides.crop {
        cfg.crop = Some(crop);
    }
    if overrides.mask_strength.is_some() || overrides.mask_feather.is_some() {
        let mut mask_cfg = cfg.mask.take().unwrap_or_default();
        if let Some(s) = overrides.mask_strength {
            mask_cfg.strength = s;
        }
        if let Some(f) = overrides.mask_feather {
            mask_cfg.feather_centipx = f;
        }
        cfg.mask = Some(mask_cfg);
    }
    if let Some(fmt) = overrides.format {
        cfg.output.format = fmt;
    }
    if let Some(comp) = overrides.compression {
        cfg.output.compression = comp;
    }
    if let Some(q) = overrides.jpeg_quality {
        cfg.output.jpeg_quality = Some(q);
    }

    Ok((cfg, notice))
}

fn check_format_matches_extension(path: &Path, format: OutputFormat) -> Result<(), JobError> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase);
    let ok = match format {
        OutputFormat::Tiff16 => matches!(ext.as_deref(), Some("tif" | "tiff")),
        OutputFormat::Jpeg => matches!(ext.as_deref(), Some("jpg" | "jpeg")),
    };
    if !ok {
        return Err(JobError::Usage(format!(
            "output extension for {} does not match requested format {:?}",
            path.display(),
            format
        )));
    }
    Ok(())
}

pub(crate) fn map_io_error(err: IoError) -> JobError {
    match err {
        IoError::OutputExists => {
            JobError::Usage("output file already exists; pass overwrite to replace it".to_string())
        }
        IoError::SameInputOutput => {
            JobError::Usage("input and output refer to the same file".to_string())
        }
        IoError::OutputIsDirectory => JobError::Usage("output path is a directory".to_string()),
        other => JobError::Io(other.to_string()),
    }
}

pub(crate) fn map_pipeline_error(err: PipelineError) -> JobError {
    match err {
        PipelineError::Cancelled => JobError::Cancelled,
        PipelineError::Core(e) => JobError::Config(e.to_string()),
        PipelineError::Model(msg) => JobError::Model(msg),
        PipelineError::InvalidMask(msg) => JobError::Usage(msg),
        PipelineError::InvalidOutput(msg) | PipelineError::Io(msg) => JobError::Io(msg),
    }
}

const fn map_pipeline_stage(stage: PipelineStage) -> Stage {
    match stage {
        PipelineStage::Upscaling => Stage::Upscaling,
        PipelineStage::Detail => Stage::Detail,
        PipelineStage::Mask => Stage::Mask,
        PipelineStage::Quantising => Stage::Quantising,
    }
}

fn resolve_finish_output(req: &FinishRequest, cfg: &FinishConfig) -> Result<PathBuf, JobError> {
    if let Some(ref explicit) = req.output {
        check_format_matches_extension(explicit, cfg.output.format)?;
        return Ok(explicit.clone());
    }
    let dir = req.output_dir.as_deref().ok_or_else(|| {
        JobError::Usage("finish request requires either output or output_dir".to_string())
    })?;
    Ok(derive_finish_output_path(
        &req.input,
        dir,
        cfg.upscale_model,
        cfg.output.format,
    ))
}

fn estimate_output_bytes(out_w: u32, out_h: u32, format: OutputFormat) -> u64 {
    let pixels = u64::from(out_w).saturating_mul(u64::from(out_h));
    match format {
        OutputFormat::Tiff16 => pixels.saturating_mul(6),
        OutputFormat::Jpeg => pixels.saturating_mul(3),
    }
}

/// Estimates output dimensions, tile count, and file size for a Finish request
/// using header-only TIFF inspection.
///
/// # Errors
/// Returns [`JobError`] if config resolution, field validation, or TIFF header
/// reading fails.
pub fn estimate_finish(req: &FinishRequest) -> Result<JobEstimate, JobError> {
    let (cfg, _) = resolve_finish_config(
        req.preset_ref.as_ref(),
        req.preset_file.as_deref(),
        &req.overrides,
    )?;
    validate_finish_fields(&cfg, req.policy).map_err(|e| JobError::Config(e.to_string()))?;

    let dims = read_finish_dims(&req.input).map_err(map_io_error)?;
    let plan =
        validate_finish(&cfg, req.policy, dims).map_err(|e| JobError::Config(e.to_string()))?;
    let out_w = plan.output_dims.width();
    let out_h = plan.output_dims.height();
    let crop_dims = ImageDims::new(plan.crop.width, plan.crop.height)
        .map_err(|e| JobError::Config(e.to_string()))?;
    let tile_count = tile_spans(crop_dims, cfg.upscale_model.tile(), cfg.overlap)
        .map_err(|e| JobError::Config(e.to_string()))?
        .len();
    let output_mp = (f64::from(out_w) * f64::from(out_h)) / 1_000_000.0;

    Ok(JobEstimate {
        input_dims: [dims.width(), dims.height()],
        output_dims: [out_w, out_h],
        output_mp,
        tile_count,
        estimated_output_bytes: estimate_output_bytes(out_w, out_h, cfg.output.format),
    })
}

struct SessionUpscaler {
    session: ModelSession,
    tile: u32,
    scale: u32,
}

impl TileUpscaler for SessionUpscaler {
    fn tile(&self) -> u32 {
        self.tile
    }

    fn scale(&self) -> u32 {
        self.scale
    }

    fn run_tile(&mut self, padded_rgb: &[f32]) -> Result<Vec<f32>, PipelineError> {
        self.session
            .upscale_tile(padded_rgb, self.tile)
            .map_err(|e| PipelineError::Model(e.to_string()))
    }
}

/// Executes a single Finish job.
///
/// # Errors
/// Returns [`JobError`] if validation, I/O, model loading, inference,
/// cancellation, or sidecar writing fails.
#[allow(clippy::too_many_lines)]
pub fn run_finish(
    req: &FinishRequest,
    cancel: &CancelToken,
    progress: &mut dyn FnMut(JobProgress),
) -> Result<JobOutcome, JobError> {
    let start = Instant::now();
    let emit = |p: &mut dyn FnMut(JobProgress), stage: Stage, done: u32, total: u32| {
        p(JobProgress {
            job: JobKind::Finish,
            stage,
            done,
            total,
        });
    };

    if cancel.is_cancelled() {
        return Err(JobError::Cancelled);
    }

    emit(progress, Stage::Validating, 0, 0);
    let (cfg, notice) = resolve_finish_config(
        req.preset_ref.as_ref(),
        req.preset_file.as_deref(),
        &req.overrides,
    )?;
    validate_finish_fields(&cfg, req.policy).map_err(|e| JobError::Config(e.to_string()))?;

    let mut warnings = Vec::new();
    if let Some(n) = notice {
        warnings.push(n);
    }
    if is_jpeg_path(&req.input) {
        warnings.push(
            "lossy 8-bit JPEG source; upscaling may amplify compression artefacts".to_string(),
        );
    }

    if cfg.output.format == OutputFormat::Tiff16
        && !tiff_compression_supported(cfg.output.compression)
    {
        return Err(JobError::Usage(format!(
            "unsupported TIFF compression {:?}",
            cfg.output.compression
        )));
    }

    let output_path = resolve_finish_output(req, &cfg)?;
    let resolved_out = resolve_output_path(&req.input, &output_path, req.policy.overwrite)
        .map_err(map_io_error)?;
    let sidecar_path = sidecar_path_for(&resolved_out);

    let input_dims = read_finish_dims(&req.input).map_err(map_io_error)?;
    let plan = validate_finish(&cfg, req.policy, input_dims)
        .map_err(|e| JobError::Config(e.to_string()))?;
    let out_w = plan.output_dims.width();
    let out_h = plan.output_dims.height();
    let est_bytes = estimate_output_bytes(out_w, out_h, cfg.output.format);

    let dest_dir = match resolved_out.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    };
    preflight_output(dest_dir, est_bytes, req.policy.overwrite, true).map_err(map_io_error)?;

    if cancel.is_cancelled() {
        return Err(JobError::Cancelled);
    }

    emit(progress, Stage::Reading, 0, 0);
    let limits = IoLimits {
        max_pixels: MAX_SOURCE_PIXELS,
    };
    let (input_image, metadata, input_sha256) =
        read_finish_input(&req.input, limits).map_err(map_io_error)?;

    let (mask_opt, mask_sha256) = match req.mask.as_deref() {
        Some(mp) => {
            let (m, sha) = read_mask(mp, limits).map_err(map_io_error)?;
            (Some(m), Some(sha))
        }
        None => (None, None),
    };

    if cancel.is_cancelled() {
        return Err(JobError::Cancelled);
    }

    emit(progress, Stage::Model, 0, 0);
    let model_dir = resolve_model_dir(req.model_dir.as_deref())?;
    let store = ModelStore::new(model_dir);
    let model_id = model_id_for_upscale(cfg.upscale_model);
    let spec = model_spec(model_id);
    let session = store
        .session(cfg.upscale_model, req.execution_provider)
        .map_err(|e| JobError::Model(e.to_string()))?;
    let actual_ep = session.execution_provider();

    if req.execution_provider == ExecutionProvider::Auto && actual_ep == ExecutionProvider::Cpu {
        warnings.push(
            "execution provider fell back from auto to CPU; inference will be slower".to_string(),
        );
    }

    if cancel.is_cancelled() {
        return Err(JobError::Cancelled);
    }

    let mut on_pipe_progress = |pp: PipelineProgress| {
        emit(progress, map_pipeline_stage(pp.stage), pp.done, pp.total);
    };

    let upscaler = SessionUpscaler {
        session,
        tile: cfg.upscale_model.tile(),
        scale: cfg.upscale_model.scale(),
    };
    let output_image = finish_image(
        input_image,
        &plan,
        mask_opt,
        Box::new(upscaler),
        cancel,
        &mut on_pipe_progress,
    )
    .map_err(map_pipeline_error)?;

    if cancel.is_cancelled() {
        return Err(JobError::Cancelled);
    }

    emit(progress, Stage::Writing, 0, 0);
    let (output_sha256, metadata_preserved) = match cfg.output.format {
        OutputFormat::Tiff16 => write_tiff_rgb16_atomic(
            &resolved_out,
            &output_image,
            metadata.as_ref(),
            cfg.output.compression,
            req.policy.overwrite,
        )
        .map_err(map_io_error)?,
        OutputFormat::Jpeg => write_jpeg_rgb8_atomic(
            &resolved_out,
            &output_image,
            metadata.as_ref(),
            cfg.output.jpeg_quality.unwrap_or(95),
            req.policy.overwrite,
        )
        .map_err(map_io_error)?,
    };

    let elapsed_ms = u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX);
    let sidecar = build_finish_sidecar(
        &req.input,
        &resolved_out,
        input_sha256,
        output_sha256,
        req.mask.as_deref(),
        mask_sha256,
        model_id_str(model_id),
        spec.sha256.to_string(),
        &cfg,
        req.policy,
        actual_ep,
        [input_dims.width(), input_dims.height()],
        [out_w, out_h],
        metadata_preserved,
        warnings.clone(),
        elapsed_ms,
    );

    write_sidecar_atomic(&sidecar_path, &resolved_out, &sidecar, req.policy.overwrite)?;

    Ok(JobOutcome {
        preview_source: Some(resolved_out.clone()),
        output_path: resolved_out,
        sidecar_path,
        warnings,
    })
}
