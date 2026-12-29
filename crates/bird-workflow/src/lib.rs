#![forbid(unsafe_code)]
//! Shared workflow orchestration, presets, sidecars, and model-store helpers
//! used by both `bird-cli` and `bird-ui`.

pub mod error;
pub mod finish;
pub mod models;
pub mod prepare;
pub mod request;
pub mod sidecar;

use bird_core::CancelToken;

pub use crate::error::JobError;
pub use crate::finish::{
    PresetSummary, builtin_finish_preset, list_presets, load_finish_preset_by_name,
    load_finish_preset_file, model_id_for_upscale, model_mode, resolve_finish_config,
};
pub use crate::models::{
    birdproc_data_dir, default_darktable_models_dir, default_model_dir, install_models,
    models_status, resolve_model_dir, user_presets_dir, verify_models,
};
pub use crate::prepare::{
    builtin_prepare_preset, derived_dng_name, load_prepare_preset_file, resolve_prepare_config,
};
pub use crate::request::{
    BuiltinPreset, FinishOverrides, FinishRequest, JobEstimate, JobKind, JobOutcome, JobProgress,
    JobRequest, PrepareOverrides, PrepareRequest, PresetRef, Stage, derive_finish_output_path,
};
pub use crate::sidecar::{
    LoadedRecipe, PrepareSidecar, Sidecar, SidecarModel, SidecarPolicy, basename_string,
    build_finish_sidecar, build_prepare_sidecar, ep_str, load_recipe_from_sidecar, sanitize_config,
    sidecar_path_for, write_sidecar_atomic,
};

/// Executes a Finish or Prepare job with unified cancellation and progress callbacks.
///
/// # Errors
/// Returns [`JobError`] if validation, I/O, model loading, inference,
/// cancellation, or sidecar writing fails.
pub fn run_job(
    request: JobRequest,
    cancel: &CancelToken,
    progress: &mut dyn FnMut(JobProgress),
) -> Result<JobOutcome, JobError> {
    match request {
        JobRequest::Finish(req) => finish::run_finish(&req, cancel, progress),
        JobRequest::Prepare(req) => prepare::run_prepare(&req, cancel, progress),
    }
}

/// Estimates output dimensions, tile count, and file size without decoding full
/// pixel buffers or running inference.
///
/// # Errors
/// Returns [`JobError`] if config resolution, validation, or header inspection fails.
pub fn estimate_job(request: &JobRequest) -> Result<JobEstimate, JobError> {
    match request {
        JobRequest::Finish(req) => finish::estimate_finish(req),
        JobRequest::Prepare(req) => prepare::estimate_prepare(req),
    }
}
