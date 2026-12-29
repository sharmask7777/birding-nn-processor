//! Built-in presets, user TOML presets, and strict `--from-sidecar` loading
//! (delegating to `bird-workflow`).

use std::path::Path;

use bird_core::FinishConfig;
use bird_workflow::JobKind;

use crate::exit::CliError;

pub(crate) use bird_workflow::PresetSummary;

fn map_wf_err(err: bird_workflow::JobError) -> CliError {
    match err {
        bird_workflow::JobError::Usage(m) | bird_workflow::JobError::Config(m) => {
            CliError::usage(m)
        }
        bird_workflow::JobError::Model(m) => CliError::model(m),
        bird_workflow::JobError::Io(m) => CliError::io(m),
        bird_workflow::JobError::SidecarFailed {
            output_path,
            message,
        } => CliError::io(format!(
            "output committed to {} without sidecar: {message}",
            output_path.display()
        )),
        bird_workflow::JobError::Cancelled => CliError::cancelled("operation cancelled"),
    }
}

/// Loads a Finish preset by name.
pub(crate) fn load_finish_preset_by_name(
    name: &str,
) -> Result<(FinishConfig, Option<String>), CliError> {
    bird_workflow::load_finish_preset_by_name(name).map_err(map_wf_err)
}

/// Loads a complete `FinishConfig` from a TOML file.
pub(crate) fn load_finish_preset_file(path: &Path) -> Result<FinishConfig, CliError> {
    bird_workflow::load_finish_preset_file(path).map_err(map_wf_err)
}

/// Loads a `FinishConfig` from a previous `.birdproc.json` sidecar.
pub(crate) fn load_finish_from_sidecar(
    path: &Path,
) -> Result<(FinishConfig, Option<String>), CliError> {
    let loaded = bird_workflow::load_recipe_from_sidecar(path).map_err(map_wf_err)?;
    Ok((loaded.config, loaded.mask_name))
}

/// Lists all available presets for `workflow`.
pub(crate) fn list_presets(workflow: &str) -> Vec<PresetSummary> {
    let kind = match workflow {
        "prepare" => JobKind::Prepare,
        _ => JobKind::Finish,
    };
    bird_workflow::list_presets(kind)
}
