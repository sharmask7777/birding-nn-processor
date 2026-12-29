//! Shared workflow error type.

use std::fmt;
use std::path::PathBuf;

/// Error returned by `bird-workflow` orchestration and helper functions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JobError {
    /// Invalid CLI/UI request, preset, or path-guard violation (exit code 2).
    Usage(String),
    /// Invalid `FinishConfig` or `PrepareConfig` / policy rejection (exit code 2).
    Config(String),
    /// Model missing, hash mismatch, or ONNX runtime failure (exit code 3).
    Model(String),
    /// I/O, RAW/DNG, or pipeline failure (exit code 4).
    Io(String),
    /// The image output was written, but writing the sidecar failed (exit code 4).
    SidecarFailed {
        /// Path of the output image that was already saved.
        output_path: PathBuf,
        /// Human-readable error message.
        message: String,
    },
    /// The job was cancelled via [`bird_core::CancelToken`] (exit code 5).
    Cancelled,
}

impl JobError {
    /// Maps this error to the unified Birdproc exit code.
    pub const fn exit_code(&self) -> u8 {
        match self {
            Self::Usage(_) | Self::Config(_) => 2,
            Self::Model(_) => 3,
            Self::Io(_) | Self::SidecarFailed { .. } => 4,
            Self::Cancelled => 5,
        }
    }
}

impl fmt::Display for JobError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Usage(msg) | Self::Config(msg) | Self::Model(msg) | Self::Io(msg) => {
                f.write_str(msg)
            }
            Self::SidecarFailed {
                output_path,
                message,
            } => {
                write!(f, "SidecarFailed for {}: {message}", output_path.display())
            }
            Self::Cancelled => f.write_str("job cancelled"),
        }
    }
}

impl std::error::Error for JobError {}
