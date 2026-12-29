//! Error types for the Birdproc processing pipeline.

use bird_core::CoreError;
use thiserror::Error;

/// Errors returned by tiled upscaling and finish pipeline operations.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum PipelineError {
    /// Processing was cancelled via [`bird_core::CancelToken`].
    #[error("pipeline cancelled")]
    Cancelled,

    /// The upscaler model reported an error.
    #[error("model error: {0}")]
    Model(String),

    /// The upscaler model returned invalid data (wrong length or non-finite values).
    #[error("invalid model output: {0}")]
    InvalidOutput(String),

    /// A subject mask was invalid or mismatched.
    #[error("invalid mask: {0}")]
    InvalidMask(String),

    /// An I/O error occurred during pipeline execution.
    #[error("I/O error: {0}")]
    Io(String),

    /// A core validation, geometry, or allocation error occurred.
    #[error(transparent)]
    Core(#[from] CoreError),
}
