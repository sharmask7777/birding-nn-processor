//! `birdproc models` subcommands: `import`, `list`, `verify`.

use std::path::Path;

use bird_models::{ModelState, ModelStore, VerifyScope, model_spec};
use serde::Serialize;

use crate::args::{ModelsArgs, ModelsCommand, model_id_str, parse_model_id};
use crate::exit::CliError;
use crate::paths::{default_darktable_models_dir, resolve_model_dir};

#[derive(Debug, Serialize)]
struct ModelListEntry {
    id: String,
    status: String,
    path: String,
    expected_sha256: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    actual_sha256: Option<String>,
}

fn state_label(state: &ModelState) -> (&'static str, Option<String>) {
    match state {
        ModelState::Installed => ("Installed", None),
        ModelState::Missing => ("Missing", None),
        ModelState::HashMismatch { actual, .. } => ("HashMismatch", Some(actual.clone())),
    }
}

pub(crate) fn run(args: &ModelsArgs) -> Result<(), CliError> {
    match &args.command {
        ModelsCommand::Import {
            from,
            model,
            model_dir,
        } => {
            let source_dir = from.clone().unwrap_or_else(default_darktable_models_dir);
            let only_model = match model.as_deref() {
                Some(raw) => Some(
                    parse_model_id(raw)
                        .ok_or_else(|| CliError::usage(format!("unknown model ID '{raw}'")))?,
                ),
                None => None,
            };
            run_import(&source_dir, only_model, model_dir.as_deref())
        }
        ModelsCommand::List { model_dir, json } => run_list(model_dir.as_deref(), *json),
        ModelsCommand::Verify {
            workflow,
            model,
            model_dir,
        } => {
            let scope = match (workflow, model.as_deref()) {
                (Some(wf), None) => VerifyScope::Workflow(wf.scope()),
                (None, Some(raw)) => {
                    let id = parse_model_id(raw)
                        .ok_or_else(|| CliError::usage(format!("unknown model ID '{raw}'")))?;
                    VerifyScope::Model(id)
                }
                (None, None) => VerifyScope::All,
                (Some(_), Some(_)) => {
                    return Err(CliError::usage(
                        "--workflow and --model are mutually exclusive",
                    ));
                }
            };
            run_verify(scope, model_dir.as_deref())
        }
    }
}

fn run_import(
    source_dir: &Path,
    only_model: Option<bird_core::ModelId>,
    model_dir: Option<&Path>,
) -> Result<(), CliError> {
    let store = ModelStore::new(resolve_model_dir(model_dir));
    let report = store
        .install_from(source_dir, only_model)
        .map_err(|e| CliError::model(format!("model import failed: {e}")))?;

    for id in &report.imported {
        println!("imported: {}", model_id_str(*id));
    }
    for id in &report.already_valid {
        println!("already valid: {}", model_id_str(*id));
    }
    for id in &report.missing {
        eprintln!("missing in source: {}", model_id_str(*id));
    }
    for id in &report.mismatched {
        eprintln!("hash mismatch: {}", model_id_str(*id));
    }

    if !report.mismatched.is_empty() {
        return Err(CliError::model(
            "one or more models failed SHA-256 verification",
        ));
    }
    if let Some(target) = only_model
        && report.missing.contains(&target)
    {
        return Err(CliError::model(format!(
            "requested model '{}' was not found in {}",
            model_id_str(target),
            source_dir.display()
        )));
    }

    Ok(())
}

fn run_list(model_dir: Option<&Path>, json: bool) -> Result<(), CliError> {
    let store = ModelStore::new(resolve_model_dir(model_dir));
    let statuses = store.verify_all();
    let entries: Vec<ModelListEntry> = statuses
        .iter()
        .map(|st| {
            let spec = model_spec(st.id);
            let (status, actual_sha256) = state_label(&st.state);
            ModelListEntry {
                id: model_id_str(st.id).to_string(),
                status: status.to_string(),
                path: st.path.display().to_string(),
                expected_sha256: spec.sha256.to_string(),
                actual_sha256,
            }
        })
        .collect();

    if json {
        let out = serde_json::to_string_pretty(&entries)
            .map_err(|e| CliError::io(format!("JSON serialization error: {e}")))?;
        println!("{out}");
    } else {
        for e in &entries {
            println!("{:<16} {:<14} {}", e.id, e.status, e.path);
        }
    }

    Ok(())
}

fn run_verify(scope: VerifyScope, model_dir: Option<&Path>) -> Result<(), CliError> {
    let store = ModelStore::new(resolve_model_dir(model_dir));
    let statuses = store.verify_scope(scope);
    let mut bad = 0usize;

    for st in &statuses {
        let (label, _) = state_label(&st.state);
        println!(
            "{:<16} {:<14} {}",
            model_id_str(st.id),
            label,
            st.path.display()
        );
        if st.state != ModelState::Installed {
            bad += 1;
        }
    }

    if bad > 0 {
        return Err(CliError::model(format!(
            "{bad} model(s) in requested scope are missing or mismatched"
        )));
    }

    Ok(())
}
