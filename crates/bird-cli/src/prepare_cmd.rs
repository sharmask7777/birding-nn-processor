//! `birdproc prepare` command implementation.

use std::collections::HashSet;
use std::fs;
use std::path::Path;
use std::time::Instant;

use bird_core::{CancelToken, MAX_SOURCE_PIXELS, PrepareConfig, RunPolicy, validate_prepare};
use bird_io::{IoError, preflight_output, resolve_output_path};
use bird_models::{ExecutionProvider, ModelStore, model_spec};
use bird_pipeline::{PipelineError, prepare_cr3};
use serde::Serialize;

use crate::args::{PrepareArgs, model_id_str};
use crate::exit::CliError;
use crate::paths::resolve_model_dir;
use crate::sidecar::{
    PrepareSidecar, build_prepare_sidecar, ep_str, sidecar_path_for, write_sidecar_atomic,
};

const BUILTIN_R7_NATURAL: &str = include_str!("../../../presets/prepare/r7-natural.toml");
const BUILTIN_FINISH_PRESETS: &[&str] = &["faithful", "feather-soft", "high-iso-rescue"];
const SUMMARY_NOTE: &str = "AI-enhanced linear DNG; darktable: disable raw denoise and RGB denoise";

#[derive(Debug, Serialize)]
struct BatchEnvelope {
    workflow: &'static str,
    succeeded: usize,
    skipped: usize,
    failed: usize,
    items: Vec<BatchItem>,
}

#[derive(Debug, Serialize)]
struct BatchItem {
    input: String,
    output: String,
    sidecar: Option<String>,
    status: &'static str,
    exit_code: u8,
    execution_provider: Option<String>,
    elapsed_ms: Option<u64>,
    warnings: Vec<String>,
    error: Option<String>,
    note: Option<&'static str>,
}

#[allow(clippy::too_many_lines)]
pub(crate) fn run(args: &PrepareArgs) -> Result<(), CliError> {
    let config = load_prepare_config(args)?;
    let policy = RunPolicy {
        allow_generative: false,
        allow_4x: false,
        overwrite: args.overwrite,
    };
    let validated =
        validate_prepare(&config, policy).map_err(|e| CliError::usage(e.to_string()))?;

    let mut seen_outputs = HashSet::new();
    let mut planned = Vec::with_capacity(args.input.len());
    for input in &args.input {
        let out_name = derived_dng_name(input)?;
        if !seen_outputs.insert(out_name.clone()) {
            return Err(CliError::usage(format!(
                "duplicate derived output filename in batch: {out_name}"
            )));
        }
        let output = args.output_dir.join(out_name);
        planned.push((input.clone(), output));
    }

    if !args.dry_run && !args.output_dir.exists() {
        fs::create_dir_all(&args.output_dir).map_err(|e| {
            CliError::io(format!(
                "could not create output directory {}: {e}",
                args.output_dir.display()
            ))
        })?;
    }

    let estimated_bytes = MAX_SOURCE_PIXELS.saturating_mul(6);
    let model_dir = resolve_model_dir(args.model_dir.as_deref());
    let store = ModelStore::new(model_dir);
    let requested_ep: ExecutionProvider = args.ep.into();

    let mut succeeded = 0usize;
    let mut skipped = 0usize;
    let mut failed = 0usize;
    let mut first_err: Option<CliError> = None;
    let mut items = Vec::with_capacity(planned.len());

    for (input, output) in &planned {
        let item_result = process_one(
            input,
            output,
            &config,
            validated.raw_model,
            policy,
            args.skip_existing,
            args.dry_run,
            estimated_bytes,
            &store,
            requested_ep,
            args.json,
        );

        match item_result {
            Ok(item) => {
                match item.status {
                    "ok" | "dry_run" => succeeded += 1,
                    "skipped" => skipped += 1,
                    _ => {}
                }
                items.push(item);
            }
            Err(err) => {
                failed += 1;
                let code = err.code();
                let msg = err.to_string();
                if first_err.is_none() {
                    first_err = Some(err);
                }
                if !args.json {
                    eprintln!("error: {}: {msg}", input.display());
                }
                items.push(BatchItem {
                    input: input.display().to_string(),
                    output: output.display().to_string(),
                    sidecar: None,
                    status: "failed",
                    exit_code: code,
                    execution_provider: None,
                    elapsed_ms: None,
                    warnings: Vec::new(),
                    error: Some(msg),
                    note: None,
                });
            }
        }
    }

    if args.json {
        let envelope = BatchEnvelope {
            workflow: "prepare",
            succeeded,
            skipped,
            failed,
            items,
        };
        let text = serde_json::to_string_pretty(&envelope)
            .map_err(|e| CliError::io(format!("failed to serialize JSON output: {e}")))?;
        println!("{text}");
    } else if planned.len() > 1 {
        println!("prepare batch: {succeeded} succeeded, {skipped} skipped, {failed} failed");
        println!("{SUMMARY_NOTE}");
    } else if let Some(item) = items.first()
        && matches!(item.status, "ok" | "dry_run")
    {
        println!("{}", item.output);
        println!("{SUMMARY_NOTE}");
    }

    if let Some(err) = first_err {
        return Err(err);
    }
    Ok(())
}

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
fn process_one(
    input: &Path,
    output: &Path,
    config: &PrepareConfig,
    model_id: bird_core::ModelId,
    policy: RunPolicy,
    skip_existing: bool,
    dry_run: bool,
    estimated_bytes: u64,
    store: &ModelStore,
    requested_ep: ExecutionProvider,
    json_mode: bool,
) -> Result<BatchItem, CliError> {
    if !input.exists() {
        return Err(CliError::io(format!(
            "input file not found: {}",
            input.display()
        )));
    }

    if skip_existing && output.exists() && !policy.overwrite {
        // Still reject SameInputOutput even when skipping.
        if let (Ok(in_abs), Ok(out_abs)) = (fs::canonicalize(input), fs::canonicalize(output))
            && in_abs == out_abs
        {
            return Err(CliError::usage("input and output paths are identical"));
        }
        return Ok(BatchItem {
            input: input.display().to_string(),
            output: output.display().to_string(),
            sidecar: None,
            status: "skipped",
            exit_code: 0,
            execution_provider: None,
            elapsed_ms: None,
            warnings: Vec::new(),
            error: None,
            note: None,
        });
    }

    let parent_exists = output
        .parent()
        .is_none_or(|p| p.as_os_str().is_empty() || p.exists());
    if !dry_run || parent_exists {
        resolve_output_path(input, output, policy.overwrite).map_err(|e| map_io_error(&e))?;
        let dest_dir = match output.parent() {
            Some(p) if !p.as_os_str().is_empty() => p,
            _ => Path::new("."),
        };
        preflight_output(dest_dir, estimated_bytes, policy.overwrite, !dry_run)
            .map_err(|e| map_io_error(&e))?;
    }

    if dry_run {
        return Ok(BatchItem {
            input: input.display().to_string(),
            output: output.display().to_string(),
            sidecar: Some(sidecar_path_for(output).display().to_string()),
            status: "dry_run",
            exit_code: 0,
            execution_provider: None,
            elapsed_ms: None,
            warnings: Vec::new(),
            error: None,
            note: Some(SUMMARY_NOTE),
        });
    }

    let cancel = CancelToken::new();
    let started = Instant::now();
    if !json_mode && requested_ep == ExecutionProvider::Auto {
        eprintln!("note: if CoreML is selected, first-run model compilation may take a minute");
    }
    let mut progress = |done: u32, total: u32| {
        let elapsed = started.elapsed().as_secs_f64();
        let eta = if done > 0 && total > done {
            (elapsed / f64::from(done)) * f64::from(total - done)
        } else {
            0.0
        };
        eprintln!("prepare: denoising tile {done}/{total} (elapsed {elapsed:.1}s, eta {eta:.1}s)");
    };

    let report = prepare_cr3(
        input,
        output,
        config,
        policy,
        store,
        requested_ep,
        &cancel,
        &mut progress,
    )
    .map_err(map_pipeline_error)?;

    let mut warnings = report.warnings;
    if requested_ep == ExecutionProvider::Auto
        && report.execution_provider == ExecutionProvider::Cpu
    {
        let msg =
            "CoreML unavailable; fell back to CPU execution provider (processing will be slower)"
                .to_owned();
        eprintln!("warning: {msg}");
        warnings.push(msg);
    }

    let model_sha = model_spec(model_id).sha256.to_owned();
    let sidecar_path = sidecar_path_for(output);
    let sidecar = build_prepare_sidecar(
        input,
        output,
        report.input_sha256,
        report.output_sha256,
        model_id_str(report.model_id),
        model_sha,
        config,
        policy,
        report.execution_provider,
        [report.input_dims.width(), report.input_dims.height()],
        [report.output_dims.width(), report.output_dims.height()],
        warnings.clone(),
        report.elapsed_ms,
    );
    write_sidecar_atomic(&sidecar_path, &sidecar, policy.overwrite)?;

    Ok(BatchItem {
        input: input.display().to_string(),
        output: output.display().to_string(),
        sidecar: Some(sidecar_path.display().to_string()),
        status: "ok",
        exit_code: 0,
        execution_provider: Some(ep_str(report.execution_provider).to_owned()),
        elapsed_ms: Some(report.elapsed_ms),
        warnings,
        error: None,
        note: Some(SUMMARY_NOTE),
    })
}

fn load_prepare_config(args: &PrepareArgs) -> Result<PrepareConfig, CliError> {
    let mut cfg = if let Some(path) = &args.from_sidecar {
        let text = fs::read_to_string(path)
            .map_err(|e| CliError::io(format!("failed to read sidecar {}: {e}", path.display())))?;
        let sidecar: PrepareSidecar = serde_json::from_str(&text).map_err(|e| {
            CliError::usage(format!("invalid Prepare sidecar {}: {e}", path.display()))
        })?;
        if sidecar.workflow != "prepare" {
            return Err(CliError::usage(format!(
                "sidecar workflow must be 'prepare', got '{}'",
                sidecar.workflow
            )));
        }
        sidecar.resolved_config
    } else if let Some(path) = &args.preset_file {
        let text = fs::read_to_string(path).map_err(|e| {
            CliError::io(format!(
                "failed to read preset file {}: {e}",
                path.display()
            ))
        })?;
        toml::from_str::<PrepareConfig>(&text).map_err(|e| {
            CliError::usage(format!(
                "invalid Prepare preset file {}: {e}",
                path.display()
            ))
        })?
    } else {
        let name = args.preset.as_deref().unwrap_or("r7-natural");
        if BUILTIN_FINISH_PRESETS.contains(&name) {
            return Err(CliError::usage(format!(
                "'{name}' is a Finish preset, not a Prepare preset"
            )));
        }
        if name == "r7-natural" {
            toml::from_str::<PrepareConfig>(BUILTIN_R7_NATURAL)
                .map_err(|e| CliError::usage(format!("invalid built-in preset: {e}")))?
        } else {
            return Err(CliError::usage(format!("unknown Prepare preset '{name}'")));
        }
    };

    if let Some(overlap) = args.overlap {
        cfg.overlap = overlap;
    }

    Ok(cfg)
}

fn derived_dng_name(input: &Path) -> Result<String, CliError> {
    let stem = input
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| CliError::usage(format!("invalid input filename: {}", input.display())))?;
    Ok(format!("{stem}.linear.dng"))
}

fn map_io_error(err: &IoError) -> CliError {
    match err {
        IoError::OutputExists | IoError::SameInputOutput => CliError::usage(err.to_string()),
        IoError::InsufficientSpace { .. } | IoError::UnsupportedFilesystem(_) | IoError::Io(_) => {
            CliError::io(err.to_string())
        }
        _ => CliError::io(err.to_string()),
    }
}

fn map_pipeline_error(err: PipelineError) -> CliError {
    match err {
        PipelineError::Core(e) => CliError::usage(e.to_string()),
        PipelineError::Cancelled => CliError::cancelled("cancelled"),
        PipelineError::Model(msg) | PipelineError::InvalidOutput(msg) => CliError::model(msg),
        PipelineError::Io(msg) => {
            if msg.contains("already exists") || msg.contains("identical") {
                CliError::usage(msg)
            } else {
                CliError::io(msg)
            }
        }
        PipelineError::InvalidMask(msg) => CliError::usage(msg),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn builtin_r7_natural_preset_parses_and_validates() {
        let cfg: PrepareConfig = toml::from_str(BUILTIN_R7_NATURAL).unwrap();
        let validated = validate_prepare(&cfg, RunPolicy::default()).unwrap();
        assert_eq!(validated.overlap, 64);
    }

    #[test]
    fn derived_dng_name_appends_linear_dng() {
        assert_eq!(
            derived_dng_name(Path::new("/tmp/IMG_1234.CR3")).unwrap(),
            "IMG_1234.linear.dng"
        );
    }
}
