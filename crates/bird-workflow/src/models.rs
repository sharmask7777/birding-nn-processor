//! Application data directories and model-store helpers.

use std::env;
use std::path::{Path, PathBuf};

use bird_core::ModelId;
use bird_models::{ImportReport, ModelStatus, ModelStore, VerifyScope};

use crate::error::JobError;
use crate::request::JobKind;

/// Returns the default Birdproc application data directory.
///
/// Precedence:
/// 1. `BIRDPROC_HOME`
/// 2. macOS `$HOME/Library/Application Support/Birdproc`
/// 3. `$XDG_DATA_HOME/birdproc`
/// 4. `$HOME/.local/share/birdproc`
///
/// # Errors
/// Returns [`JobError::Usage`] if none of the environment variables are set.
pub fn birdproc_data_dir() -> Result<PathBuf, JobError> {
    if let Some(home) = env::var_os("BIRDPROC_HOME")
        && !home.is_empty()
    {
        return Ok(PathBuf::from(home));
    }

    #[cfg(target_os = "macos")]
    {
        if let Some(home) = env::var_os("HOME") {
            return Ok(PathBuf::from(home)
                .join("Library")
                .join("Application Support")
                .join("Birdproc"));
        }
    }

    if let Some(xdg) = env::var_os("XDG_DATA_HOME") {
        return Ok(PathBuf::from(xdg).join("birdproc"));
    }

    if let Some(home) = env::var_os("HOME") {
        return Ok(PathBuf::from(home)
            .join(".local")
            .join("share")
            .join("birdproc"));
    }

    Err(JobError::Usage(
        "could not determine Birdproc data directory (set BIRDPROC_HOME or HOME)".to_string(),
    ))
}

/// Returns the user presets directory for a workflow (`finish` or `prepare`).
///
/// # Errors
/// Returns [`JobError::Usage`] if the data directory cannot be determined.
pub fn user_presets_dir(kind: JobKind) -> Result<PathBuf, JobError> {
    let sub = match kind {
        JobKind::Finish => "finish",
        JobKind::Prepare => "prepare",
    };
    Ok(birdproc_data_dir()?.join("presets").join(sub))
}

/// Returns the default model store directory (`<data-dir>/models`).
///
/// # Errors
/// Returns [`JobError::Usage`] if the data directory cannot be determined.
pub fn default_model_dir() -> Result<PathBuf, JobError> {
    Ok(birdproc_data_dir()?.join("models"))
}

/// Returns the default darktable model source directory for `models import`.
pub fn default_darktable_models_dir() -> PathBuf {
    env::var_os("HOME").map_or_else(
        || PathBuf::from(".local/share/darktable/models"),
        |home| PathBuf::from(home).join(".local/share/darktable/models"),
    )
}

/// Resolves the model store directory:
/// `explicit` > `BIRDPROC_MODEL_DIR` > [`default_model_dir`].
///
/// # Errors
/// Returns [`JobError::Usage`] if no explicit or env dir is set and the data
/// directory cannot be determined.
pub fn resolve_model_dir(explicit: Option<&Path>) -> Result<PathBuf, JobError> {
    if let Some(dir) = explicit {
        return Ok(dir.to_path_buf());
    }
    if let Some(env_dir) = env::var_os("BIRDPROC_MODEL_DIR")
        && !env_dir.is_empty()
    {
        return Ok(PathBuf::from(env_dir));
    }
    default_model_dir()
}

/// Returns the verification status of every known model in the store.
///
/// # Errors
/// Returns [`JobError::Usage`] if the model directory cannot be resolved.
pub fn models_status(model_dir: Option<&Path>) -> Result<Vec<ModelStatus>, JobError> {
    let store = ModelStore::new(resolve_model_dir(model_dir)?);
    Ok(store.verify_all())
}

/// Verifies models in `scope` within the resolved model store.
///
/// # Errors
/// Returns [`JobError::Usage`] if the model directory cannot be resolved.
pub fn verify_models(
    scope: VerifyScope,
    model_dir: Option<&Path>,
) -> Result<Vec<ModelStatus>, JobError> {
    let store = ModelStore::new(resolve_model_dir(model_dir)?);
    Ok(store.verify_scope(scope))
}

/// Installs (copies and SHA-256 verifies) models from `from` into the store.
///
/// # Errors
/// Returns [`JobError::Usage`] if the model directory cannot be resolved, or
/// [`JobError::Model`] if importing fails.
pub fn install_models(
    from: &Path,
    only: Option<ModelId>,
    model_dir: Option<&Path>,
) -> Result<ImportReport, JobError> {
    let store = ModelStore::new(resolve_model_dir(model_dir)?);
    store
        .install_from(from, only)
        .map_err(|e| JobError::Model(format!("model import failed: {e}")))
}
