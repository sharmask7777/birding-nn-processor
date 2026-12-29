//! `birdproc finish` command implementation.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::Instant;

use bird_core::{
    CancelToken, CropRect, FinishConfig, ImageDims, MAX_OUTPUT_PIXELS, MAX_SOURCE_PIXELS, Mode,
    ModelId, OutputFormat, RunPolicy, TiffCompression, UpscaleModel, parse_centipx, tile_spans,
    validate_finish, validate_finish_fields,
};
use bird_io::{
    IoError, IoLimits, is_jpeg_path, preflight_output, read_finish_dims, read_finish_input,
    read_mask, resolve_output_path, tiff_compression_supported, write_jpeg_rgb8_atomic,
    write_tiff_rgb16_atomic,
};
use bird_models::{ExecutionProvider, ModelSession, ModelStore, model_spec};
use bird_pipeline::{PipelineError, PipelineProgress, PipelineStage, TileUpscaler, finish_image};
use serde::Serialize;

use crate::args::{FinishArgs, model_id_str, parse_model_id};
use crate::exit::CliError;
use crate::paths::resolve_model_dir;
use crate::recipe::{
    load_finish_from_sidecar, load_finish_preset_by_name, load_finish_preset_file,
};
use crate::sidecar::{build_finish_sidecar, ep_str, sidecar_path_for, write_sidecar_atomic};

#[derive(Debug, Serialize)]
struct BatchEnvelope {
    workflow: &'static str,
    succeeded: usize,
    skipped: usize,
    failed: usize,
    items: Vec<BatchItemReport>,
}

#[derive(Debug, Serialize)]
struct BatchItemReport {
    input: String,
    output: Option<String>,
    status: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    sidecar: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    input_dims: Option<[u32; 2]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    output_dims: Option<[u32; 2]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    output_mp: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    tile_count: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    estimated_output_mb: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    execution_provider: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    warnings: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    exit_code: Option<u8>,
}

fn upscale_model_from_id(id: ModelId) -> Result<UpscaleModel, CliError> {
    match id {
        ModelId::RealPlkSrX2 => Ok(UpscaleModel::RealPlkSrX2),
        ModelId::RealPlkSrX4 => Ok(UpscaleModel::RealPlkSrX4),
        ModelId::BsrGanX2 => Ok(UpscaleModel::BsrGanX2),
        ModelId::BsrGanX4 => Ok(UpscaleModel::BsrGanX4),
        ModelId::Okeinla => Err(CliError::usage(
            "model 'okeinla' is for the prepare workflow, not finish",
        )),
    }
}

const fn model_id_for_upscale(model: UpscaleModel) -> ModelId {
    match model {
        UpscaleModel::RealPlkSrX2 => ModelId::RealPlkSrX2,
        UpscaleModel::RealPlkSrX4 => ModelId::RealPlkSrX4,
        UpscaleModel::BsrGanX2 => ModelId::BsrGanX2,
        UpscaleModel::BsrGanX4 => ModelId::BsrGanX4,
    }
}

const fn model_mode(model: UpscaleModel) -> Mode {
    match model {
        UpscaleModel::RealPlkSrX2 | UpscaleModel::RealPlkSrX4 => Mode::Faithful,
        UpscaleModel::BsrGanX2 | UpscaleModel::BsrGanX4 => Mode::Rescue,
    }
}

fn parse_crop(raw: &str) -> Result<CropRect, CliError> {
    let parts: Vec<&str> = raw.split(',').collect();
    if parts.len() != 4 {
        return Err(CliError::usage(format!(
            "invalid --crop '{raw}': expected x,y,w,h"
        )));
    }
    let parse_u32 = |s: &str| {
        s.trim()
            .parse::<u32>()
            .map_err(|_| CliError::usage(format!("invalid --crop integer '{s}'")))
    };
    Ok(CropRect {
        x: parse_u32(parts[0])?,
        y: parse_u32(parts[1])?,
        width: parse_u32(parts[2])?,
        height: parse_u32(parts[3])?,
    })
}

const fn output_ext(format: OutputFormat) -> &'static str {
    match format {
        OutputFormat::Tiff16 => "tif",
        OutputFormat::Jpeg => "jpg",
    }
}

fn check_format_matches_extension(path: &Path, format: OutputFormat) -> Result<(), CliError> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map_or_default(str::to_ascii_lowercase);
    let ok = match format {
        OutputFormat::Tiff16 => matches!(ext.as_str(), "tif" | "tiff"),
        OutputFormat::Jpeg => matches!(ext.as_str(), "jpg" | "jpeg"),
    };
    if !ok {
        return Err(CliError::usage(format!(
            "output extension '.{ext}' does not match format {:?} for {}",
            format,
            path.display()
        )));
    }
    Ok(())
}

fn derive_output_path(
    input: &Path,
    output_dir: Option<&Path>,
    scale: u32,
    format: OutputFormat,
) -> PathBuf {
    let stem = input.file_stem().map_or_else(
        || "output".to_string(),
        |s| s.to_string_lossy().into_owned(),
    );
    let filename = format!("{stem}_x{scale}.{}", output_ext(format));
    if let Some(dir) = output_dir {
        dir.join(filename)
    } else if let Some(parent) = input.parent()
        && !parent.as_os_str().is_empty()
    {
        parent.join(filename)
    } else {
        PathBuf::from(filename)
    }
}

fn map_io_error(err: IoError) -> CliError {
    match err {
        IoError::OutputExists => {
            CliError::usage("output file already exists; pass --overwrite to replace it")
        }
        IoError::SameInputOutput => CliError::usage("input and output refer to the same file"),
        IoError::OutputIsDirectory => CliError::usage("output path is a directory"),
        other => CliError::io(other.to_string()),
    }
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

fn map_pipeline_error(err: PipelineError) -> CliError {
    match err {
        PipelineError::Cancelled => CliError::cancelled("operation cancelled"),
        PipelineError::Core(c) => CliError::usage(c.to_string()),
        PipelineError::Model(m) => CliError::model(m),
        PipelineError::InvalidMask(msg) => CliError::usage(msg),
        PipelineError::InvalidOutput(msg) | PipelineError::Io(msg) => CliError::io(msg),
    }
}

fn resolve_config(args: &FinishArgs) -> Result<(FinishConfig, Vec<String>), CliError> {
    let mut warnings = Vec::new();
    let (mut cfg, sidecar_mask_name) = if let Some(ref preset_file) = args.preset_file {
        (load_finish_preset_file(preset_file)?, None)
    } else if let Some(ref sidecar_path) = args.from_sidecar {
        let (c, mname) = load_finish_from_sidecar(sidecar_path)?;
        (c, mname)
    } else {
        let name = args.preset.as_deref().unwrap_or("faithful");
        let (c, notice) = load_finish_preset_by_name(name)?;
        if let Some(n) = notice {
            eprintln!("note: {n}");
        }
        (c, None)
    };

    if sidecar_mask_name.is_some() && args.mask.is_none() {
        return Err(CliError::usage(
            "sidecar used a mask, but sanitized sidecars do not store absolute mask paths; pass --mask explicitly",
        ));
    }

    if let Some(ref raw_model) = args.model {
        let id = parse_model_id(raw_model)
            .ok_or_else(|| CliError::usage(format!("unknown model ID '{raw_model}'")))?;
        let requested = upscale_model_from_id(id)?;
        let req_mode = model_mode(requested);
        let preset_mode = model_mode(cfg.upscale_model);
        if req_mode != preset_mode {
            let hint = match req_mode {
                Mode::Rescue => "pass --preset rescue",
                Mode::Faithful => "pass --preset faithful",
            };
            return Err(CliError::usage(format!(
                "model '{raw_model}' requires {req_mode:?} mode, which does not match preset mode {preset_mode:?}; {hint}"
            )));
        }
        cfg.upscale_model = requested;
    }

    if let Some(overlap) = args.overlap {
        cfg.overlap = overlap;
    }
    if let Some(amount) = args.detail_amount {
        cfg.detail.amount = amount;
    }
    if let Some(ref radius_str) = args.detail_radius {
        cfg.detail.radius_centipx = parse_centipx(radius_str, 20, 200)
            .map_err(|e| CliError::usage(format!("invalid --detail-radius '{radius_str}': {e}")))?;
    }
    if let Some(threshold) = args.detail_threshold {
        cfg.detail.threshold = threshold;
    }

    if args.mask_strength.is_some() || args.mask_feather.is_some() || args.mask.is_some() {
        let mut mask_cfg = cfg.mask.take().unwrap_or_default();
        if let Some(strength) = args.mask_strength {
            mask_cfg.strength = strength;
        }
        if let Some(ref feather_str) = args.mask_feather {
            mask_cfg.feather_centipx = parse_centipx(feather_str, 0, 6400).map_err(|e| {
                CliError::usage(format!("invalid --mask-feather '{feather_str}': {e}"))
            })?;
        }
        cfg.mask = Some(mask_cfg);
    }

    if let Some(ref crop_str) = args.crop {
        cfg.crop = Some(parse_crop(crop_str)?);
    }
    if let Some(fmt) = args.format {
        cfg.output.format = fmt.into();
    }
    if let Some(comp) = args.compression {
        cfg.output.compression = comp.into();
    }
    if let Some(q) = args.jpeg_quality {
        cfg.output.jpeg_quality = Some(q);
    }

    if cfg.output.format == OutputFormat::Jpeg && cfg.output.compression == TiffCompression::Deflate
    {
        return Err(CliError::usage(
            "--compression deflate is only valid for TIFF output, not JPEG",
        ));
    }

    if cfg.output.format == OutputFormat::Tiff16
        && !tiff_compression_supported(cfg.output.compression)
    {
        return Err(CliError::usage(format!(
            "TIFF compression {:?} is not supported by this build",
            cfg.output.compression
        )));
    }

    if args.mask.is_some() && cfg.detail.amount == 0 {
        let w = "mask provided with --detail-amount 0; the mask will have no effect".to_string();
        eprintln!("warning: {w}");
        warnings.push(w);
    }

    let policy = RunPolicy {
        allow_generative: args.allow_generative,
        allow_4x: args.allow_4x,
        overwrite: args.overwrite,
    };
    validate_finish_fields(&cfg, policy).map_err(|e| CliError::usage(e.to_string()))?;

    Ok((cfg, warnings))
}

#[allow(clippy::cast_precision_loss)]
fn estimate_output_bytes(out_w: u32, out_h: u32, format: OutputFormat) -> u64 {
    let pixels = u64::from(out_w).saturating_mul(u64::from(out_h));
    match format {
        OutputFormat::Tiff16 => pixels.saturating_mul(6),
        OutputFormat::Jpeg => pixels.saturating_mul(3),
    }
}

#[allow(clippy::too_many_lines)]
pub(crate) fn run(args: &FinishArgs) -> Result<(), CliError> {
    if args.input.len() > 1 && args.output.is_some() {
        return Err(CliError::usage(
            "--output cannot be used with multiple --input files; use --output-dir",
        ));
    }

    let (cfg, base_warnings) = resolve_config(args)?;
    let policy = RunPolicy {
        allow_generative: args.allow_generative,
        allow_4x: args.allow_4x,
        overwrite: args.overwrite,
    };

    // Enforce policy flags before model lookup or reading full pixels.
    if model_mode(cfg.upscale_model) == Mode::Rescue && !policy.allow_generative {
        return Err(CliError::usage(
            "rescue mode uses a generative model; pass --allow-generative (allow_generative = true) to proceed",
        ));
    }
    if cfg.upscale_model.scale() == 4 && !policy.allow_4x {
        return Err(CliError::usage(
            "4x upscaling requires --allow-4x (allow_4x = true)",
        ));
    }

    let scale = cfg.upscale_model.scale();
    let mut planned: Vec<(PathBuf, PathBuf)> = Vec::with_capacity(args.input.len());
    let mut seen_outputs: HashSet<PathBuf> = HashSet::new();

    for input in &args.input {
        let raw_out = args.output.clone().unwrap_or_else(|| {
            derive_output_path(input, args.output_dir.as_deref(), scale, cfg.output.format)
        });
        check_format_matches_extension(&raw_out, cfg.output.format)?;
        if !seen_outputs.insert(raw_out.clone()) {
            return Err(CliError::usage(format!(
                "duplicate derived output filename in batch: {}",
                raw_out.display()
            )));
        }
        planned.push((input.clone(), raw_out));
    }

    let requested_ep: ExecutionProvider = args.ep.into();
    let model_dir = resolve_model_dir(args.model_dir.as_deref());
    let mut succeeded = 0usize;
    let mut skipped = 0usize;
    let mut failed = 0usize;
    let mut first_error: Option<CliError> = None;
    let mut items = Vec::with_capacity(planned.len());

    for (input_path, raw_output_path) in planned {
        let result = process_one(
            &input_path,
            &raw_output_path,
            &cfg,
            args.mask.as_deref(),
            policy,
            requested_ep,
            &model_dir,
            args.skip_existing,
            args.dry_run,
            &base_warnings,
        );

        match result {
            Ok(item) => {
                match item.status {
                    "skipped" => skipped += 1,
                    _ => succeeded += 1,
                }
                items.push(item);
            }
            Err(err) => {
                failed += 1;
                eprintln!("error ({}): {err}", input_path.display());
                items.push(BatchItemReport {
                    input: input_path.display().to_string(),
                    output: Some(raw_output_path.display().to_string()),
                    status: "failed",
                    sidecar: None,
                    input_dims: None,
                    output_dims: None,
                    output_mp: None,
                    tile_count: None,
                    estimated_output_mb: None,
                    execution_provider: None,
                    warnings: base_warnings.clone(),
                    error: Some(err.message().to_string()),
                    exit_code: Some(err.code()),
                });
                if first_error.is_none() {
                    first_error = Some(err);
                }
            }
        }
    }

    if args.json {
        let envelope = BatchEnvelope {
            workflow: "finish",
            succeeded,
            skipped,
            failed,
            items,
        };
        let out = serde_json::to_string_pretty(&envelope)
            .map_err(|e| CliError::io(format!("JSON serialization error: {e}")))?;
        println!("{out}");
    } else {
        eprintln!("finish summary: succeeded={succeeded} skipped={skipped} failed={failed}");
    }

    if let Some(err) = first_error {
        return Err(err);
    }
    Ok(())
}

#[allow(
    clippy::too_many_arguments,
    clippy::cast_precision_loss,
    clippy::too_many_lines
)]
fn process_one(
    input_path: &Path,
    raw_output_path: &Path,
    cfg: &FinishConfig,
    mask_path_opt: Option<&Path>,
    policy: RunPolicy,
    requested_ep: ExecutionProvider,
    model_dir: &Path,
    skip_existing: bool,
    dry_run: bool,
    base_warnings: &[String],
) -> Result<BatchItemReport, CliError> {
    let resolved_output = match resolve_output_path(input_path, raw_output_path, policy.overwrite) {
        Ok(p) => p,
        Err(IoError::OutputExists) if skip_existing => {
            eprintln!("skipping existing output: {}", raw_output_path.display());
            return Ok(BatchItemReport {
                input: input_path.display().to_string(),
                output: Some(raw_output_path.display().to_string()),
                status: "skipped",
                sidecar: None,
                input_dims: None,
                output_dims: None,
                output_mp: None,
                tile_count: None,
                estimated_output_mb: None,
                execution_provider: None,
                warnings: base_warnings.to_vec(),
                error: None,
                exit_code: None,
            });
        }
        Err(e) => return Err(map_io_error(e)),
    };

    let input_dims = read_finish_dims(input_path).map_err(map_io_error)?;
    let plan =
        validate_finish(cfg, policy, input_dims).map_err(|e| CliError::usage(e.to_string()))?;

    let out_w = plan.output_dims.width();
    let out_h = plan.output_dims.height();
    let est_bytes = estimate_output_bytes(out_w, out_h, cfg.output.format);
    let output_mp = (f64::from(out_w) * f64::from(out_h)) / 1_000_000.0;
    let est_mb = (est_bytes as f64) / (1024.0 * 1024.0);
    let crop_dims = ImageDims::new(plan.crop.width, plan.crop.height)
        .map_err(|e| CliError::usage(e.to_string()))?;
    let tile_count = tile_spans(crop_dims, cfg.upscale_model.tile(), cfg.overlap)
        .map_err(|e| CliError::usage(e.to_string()))?
        .len();

    let dest_dir = match resolved_output.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    };
    preflight_output(dest_dir, est_bytes, policy.overwrite, !dry_run).map_err(map_io_error)?;

    let mut warnings = base_warnings.to_vec();
    if is_jpeg_path(input_path) {
        let w = "lossy 8-bit JPEG source; upscaling may amplify compression artefacts".to_string();
        eprintln!("warning: {w}");
        warnings.push(w);
    }

    if dry_run {
        let cap_mp = (MAX_OUTPUT_PIXELS as f64) / 1_000_000.0;
        eprintln!(
            "dry-run: {} -> {} | {}x{} -> {}x{} ({:.2} MP / {:.0} MP cap) | tiles={tile_count} | est={est_mb:.1} MiB | ep={}",
            input_path.display(),
            resolved_output.display(),
            input_dims.width(),
            input_dims.height(),
            out_w,
            out_h,
            output_mp,
            cap_mp,
            ep_str(requested_ep),
        );
        return Ok(BatchItemReport {
            input: input_path.display().to_string(),
            output: Some(resolved_output.display().to_string()),
            status: "dry_run",
            sidecar: None,
            input_dims: Some([input_dims.width(), input_dims.height()]),
            output_dims: Some([out_w, out_h]),
            output_mp: Some(output_mp),
            tile_count: Some(tile_count),
            estimated_output_mb: Some(est_mb),
            execution_provider: Some(ep_str(requested_ep).to_string()),
            warnings,
            error: None,
            exit_code: None,
        });
    }

    let start = Instant::now();

    let limits = IoLimits {
        max_pixels: MAX_SOURCE_PIXELS,
    };
    let (input_image, metadata, input_sha256) =
        read_finish_input(input_path, limits).map_err(map_io_error)?;

    let (mask_opt, mask_sha256) = match mask_path_opt {
        Some(mp) => {
            let (m, sha) = read_mask(mp, limits).map_err(map_io_error)?;
            (Some(m), Some(sha))
        }
        None => (None, None),
    };

    let model_id = model_id_for_upscale(cfg.upscale_model);
    let spec = model_spec(model_id);
    let model_name = model_id_str(model_id);
    eprintln!("loading model {model_name} (CoreML compilation may take a moment on first run)...");

    let store = ModelStore::new(model_dir.to_path_buf());
    let session = store
        .session(cfg.upscale_model, requested_ep)
        .map_err(|e| CliError::model(e.to_string()))?;
    let actual_ep = session.execution_provider();

    if requested_ep == ExecutionProvider::Auto && actual_ep == ExecutionProvider::Cpu {
        let w =
            "execution provider fell back from auto to CPU; inference will be slower".to_string();
        eprintln!("warning: {w}");
        warnings.push(w);
    }

    let cancel = CancelToken::new();
    let mut progress = |p: PipelineProgress| {
        let stage = match p.stage {
            PipelineStage::Upscaling => "upscaling",
            PipelineStage::Detail => "detail",
            PipelineStage::Mask => "mask",
            PipelineStage::Quantising => "quantising",
        };
        let elapsed = start.elapsed().as_secs_f64();
        eprintln!("  [{stage}] {}/{} ({elapsed:.1}s)", p.done, p.total);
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
        &cancel,
        &mut progress,
    )
    .map_err(map_pipeline_error)?;

    let (output_sha256, metadata_preserved) = match cfg.output.format {
        OutputFormat::Tiff16 => write_tiff_rgb16_atomic(
            &resolved_output,
            &output_image,
            metadata.as_ref(),
            cfg.output.compression,
            policy.overwrite,
        )
        .map_err(map_io_error)?,
        OutputFormat::Jpeg => write_jpeg_rgb8_atomic(
            &resolved_output,
            &output_image,
            metadata.as_ref(),
            cfg.output.jpeg_quality.unwrap_or(95),
            policy.overwrite,
        )
        .map_err(map_io_error)?,
    };

    let elapsed_ms = u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX);
    let sidecar_path = sidecar_path_for(&resolved_output);
    let sidecar = build_finish_sidecar(
        input_path,
        &resolved_output,
        input_sha256,
        output_sha256,
        mask_path_opt,
        mask_sha256,
        model_name,
        spec.sha256.to_string(),
        cfg,
        policy,
        actual_ep,
        [input_dims.width(), input_dims.height()],
        [out_w, out_h],
        metadata_preserved,
        warnings.clone(),
        elapsed_ms,
    );

    if let Err(e) = write_sidecar_atomic(&sidecar_path, &sidecar, policy.overwrite) {
        return Err(CliError::io(format!(
            "output committed to {} without sidecar: {e}",
            resolved_output.display()
        )));
    }

    Ok(BatchItemReport {
        input: input_path.display().to_string(),
        output: Some(resolved_output.display().to_string()),
        status: "succeeded",
        sidecar: Some(sidecar_path.display().to_string()),
        input_dims: Some([input_dims.width(), input_dims.height()]),
        output_dims: Some([out_w, out_h]),
        output_mp: Some(output_mp),
        tile_count: Some(tile_count),
        estimated_output_mb: Some(est_mb),
        execution_provider: Some(ep_str(actual_ep).to_string()),
        warnings,
        error: None,
        exit_code: None,
    })
}
