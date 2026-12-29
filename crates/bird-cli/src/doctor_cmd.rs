//! `birdproc doctor` subcommand.

use std::env;
use std::fs;
use std::path::PathBuf;

use bird_models::{ModelState, ModelStore};
use serde::Serialize;

use crate::args::{DoctorArgs, model_id_str};
use crate::exit::CliError;
use crate::paths::resolve_model_dir;

#[derive(Debug, Serialize)]
struct DoctorReport {
    model_dir: String,
    models_installed: usize,
    models_total: usize,
    coreml_available: bool,
    cpu_available: bool,
    darktable_cli: Option<String>,
    cache_dir: String,
    cache_writable: bool,
}

fn find_in_path(name: &str) -> Option<PathBuf> {
    let path_var = env::var_os("PATH")?;
    for dir in env::split_paths(&path_var) {
        let candidate = dir.join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn check_writable(dir: &std::path::Path) -> bool {
    if fs::create_dir_all(dir).is_err() {
        return false;
    }
    tempfile::NamedTempFile::new_in(dir).is_ok()
}

pub(crate) fn run(args: &DoctorArgs) -> Result<(), CliError> {
    let model_dir = resolve_model_dir(args.model_dir.as_deref());
    let store = ModelStore::new(model_dir.clone());
    let statuses = store.verify_all();
    let installed = statuses
        .iter()
        .filter(|s| s.state == ModelState::Installed)
        .count();
    let cache_dir = store.coreml_cache_dir();
    let cache_writable = check_writable(&cache_dir);
    let coreml_available = cfg!(target_os = "macos");
    let darktable_cli = find_in_path("darktable-cli").map(|p| p.display().to_string());

    let report = DoctorReport {
        model_dir: model_dir.display().to_string(),
        models_installed: installed,
        models_total: statuses.len(),
        coreml_available,
        cpu_available: true,
        darktable_cli,
        cache_dir: cache_dir.display().to_string(),
        cache_writable,
    };

    if args.json {
        let out = serde_json::to_string_pretty(&report)
            .map_err(|e| CliError::io(format!("JSON serialization error: {e}")))?;
        println!("{out}");
    } else {
        println!("model_dir:        {}", report.model_dir);
        println!(
            "models:           {}/{} installed",
            report.models_installed, report.models_total
        );
        for st in &statuses {
            let label = match st.state {
                ModelState::Installed => "Installed",
                ModelState::Missing => "Missing",
                ModelState::HashMismatch { .. } => "HashMismatch",
            };
            println!("  {:<16} {}", model_id_str(st.id), label);
        }
        println!("coreml_available: {}", report.coreml_available);
        println!("cpu_available:    {}", report.cpu_available);
        println!(
            "darktable-cli:    {}",
            report.darktable_cli.as_deref().unwrap_or("not found")
        );
        println!(
            "cache_dir:        {} (writable: {})",
            report.cache_dir, report.cache_writable
        );
    }

    Ok(())
}
