//! Built-in presets, user TOML presets, and strict `--from-sidecar` loading.

use std::fs;
use std::path::Path;

use bird_core::{FINISH_SCHEMA_VERSION, FinishConfig, Mode, UpscaleModel};
use serde::Deserialize;

use crate::exit::CliError;
use crate::paths::user_presets_dir;

/// Summary of a preset for `presets list`.
#[derive(Debug, Clone, serde::Serialize)]
pub(crate) struct PresetSummary {
    pub(crate) name: String,
    pub(crate) workflow: String,
    pub(crate) source: String,
}

/// Returns a built-in Finish preset by name, if it exists.
pub(crate) fn builtin_finish_preset(name: &str) -> Option<FinishConfig> {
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

/// Loads a Finish preset by name. User presets in `<data-dir>/presets/finish`
/// take precedence over built-ins and return a shadowing notice if so.
pub(crate) fn load_finish_preset_by_name(
    name: &str,
) -> Result<(FinishConfig, Option<String>), CliError> {
    let user_path = user_presets_dir("finish").join(format!("{name}.toml"));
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

    builtin_finish_preset(name)
        .map(|cfg| (cfg, None))
        .ok_or_else(|| CliError::usage(format!("unknown finish preset '{name}'")))
}

/// Loads a complete `FinishConfig` from a TOML file.
pub(crate) fn load_finish_preset_file(path: &Path) -> Result<FinishConfig, CliError> {
    let text = fs::read_to_string(path).map_err(|e| {
        CliError::usage(format!(
            "failed to read preset file {}: {e}",
            path.display()
        ))
    })?;
    toml::from_str::<FinishConfig>(&text)
        .map_err(|e| CliError::usage(format!("invalid preset TOML {}: {e}", path.display())))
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

/// Loads a `FinishConfig` from a previous `.birdproc.json` sidecar.
///
/// Validates `schema_version == 1` and `workflow == "finish"`, strips the
/// sanitized `mask.path`, and returns `(config, mask_name)`. Never restores
/// opt-in flags (`allow_generative`, `allow_4x`, `overwrite`).
pub(crate) fn load_finish_from_sidecar(
    path: &Path,
) -> Result<(FinishConfig, Option<String>), CliError> {
    let text = fs::read_to_string(path)
        .map_err(|e| CliError::usage(format!("failed to read sidecar {}: {e}", path.display())))?;
    let env: SidecarReplayEnvelope = serde_json::from_str(&text)
        .map_err(|e| CliError::usage(format!("invalid sidecar JSON {}: {e}", path.display())))?;

    if env.schema_version != FINISH_SCHEMA_VERSION {
        return Err(CliError::usage(format!(
            "unsupported sidecar schema_version {} (expected {FINISH_SCHEMA_VERSION})",
            env.schema_version
        )));
    }
    if env.workflow != "finish" {
        return Err(CliError::usage(format!(
            "sidecar workflow '{}' does not match 'finish'",
            env.workflow
        )));
    }

    let cfg = env.resolved_config;

    Ok((cfg, env.mask_name))
}

/// Lists all available presets for `workflow`.
pub(crate) fn list_presets(workflow: &str) -> Vec<PresetSummary> {
    let mut out = Vec::new();
    if workflow == "finish" {
        for name in ["faithful", "rescue"] {
            out.push(PresetSummary {
                name: name.to_string(),
                workflow: workflow.to_string(),
                source: "builtin".to_string(),
            });
        }
    }

    let dir = user_presets_dir(workflow);
    if let Ok(entries) = fs::read_dir(&dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) == Some("toml")
                && let Some(stem) = path.file_stem().and_then(|s| s.to_str())
            {
                out.push(PresetSummary {
                    name: stem.to_string(),
                    workflow: workflow.to_string(),
                    source: "user".to_string(),
                });
            }
        }
    }

    out
}
