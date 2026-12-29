//! Application data directory and model store path helpers (delegating to `bird-workflow`).

use std::path::{Path, PathBuf};

/// Returns the default darktable model source directory for `models import`.
pub(crate) fn default_darktable_models_dir() -> PathBuf {
    bird_workflow::default_darktable_models_dir()
}

/// Resolves the model store directory:
/// `--model-dir` > `BIRDPROC_MODEL_DIR` > `<data-dir>/models`.
pub(crate) fn resolve_model_dir(explicit: Option<&Path>) -> PathBuf {
    bird_workflow::resolve_model_dir(explicit).unwrap_or_else(|_| PathBuf::from(".birdproc/models"))
}
