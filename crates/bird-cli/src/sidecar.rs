//! Sanitized `.birdproc.json` sidecar helpers (re-exported from `bird-workflow`).

use std::path::Path;

use serde::Serialize;

use crate::exit::CliError;

pub(crate) use bird_workflow::{
    PrepareSidecar, build_finish_sidecar, build_prepare_sidecar, ep_str, sidecar_path_for,
};

/// Atomically writes `sidecar` to `path` respecting `overwrite`.
pub(crate) fn write_sidecar_atomic<T: Serialize>(
    path: &Path,
    sidecar: &T,
    overwrite: bool,
) -> Result<(), CliError> {
    bird_workflow::write_sidecar_atomic(path, path, sidecar, overwrite)
        .map_err(|e| CliError::io(e.to_string()))
}
