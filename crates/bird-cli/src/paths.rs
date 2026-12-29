//! Application data directory and model store path helpers.

use std::env;
use std::path::{Path, PathBuf};

/// Returns the default Birdproc application data directory.
///
/// On macOS this is `$HOME/Library/Application Support/birdproc`;
/// on other platforms it falls back to `$XDG_DATA_HOME/birdproc` or
/// `$HOME/.local/share/birdproc`.
pub(crate) fn birdproc_data_dir() -> PathBuf {
    #[cfg(target_os = "macos")]
    {
        if let Some(home) = env::var_os("HOME") {
            return PathBuf::from(home)
                .join("Library")
                .join("Application Support")
                .join("birdproc");
        }
    }

    if let Some(xdg) = env::var_os("XDG_DATA_HOME") {
        return PathBuf::from(xdg).join("birdproc");
    }

    if let Some(home) = env::var_os("HOME") {
        return PathBuf::from(home)
            .join(".local")
            .join("share")
            .join("birdproc");
    }

    PathBuf::from(".birdproc")
}

/// Returns the user presets directory for a workflow (`"finish"` or `"prepare"`).
pub(crate) fn user_presets_dir(workflow: &str) -> PathBuf {
    birdproc_data_dir().join("presets").join(workflow)
}

/// Returns the default darktable model source directory for `models import`.
pub(crate) fn default_darktable_models_dir() -> PathBuf {
    env::var_os("HOME").map_or_else(
        || PathBuf::from(".local/share/darktable/models"),
        |home| PathBuf::from(home).join(".local/share/darktable/models"),
    )
}

/// Resolves the model store directory:
/// `--model-dir` > `BIRDPROC_MODEL_DIR` > `<data-dir>/models`.
pub(crate) fn resolve_model_dir(explicit: Option<&Path>) -> PathBuf {
    if let Some(dir) = explicit {
        return dir.to_path_buf();
    }
    if let Some(env_dir) = env::var_os("BIRDPROC_MODEL_DIR") {
        return PathBuf::from(env_dir);
    }
    birdproc_data_dir().join("models")
}
