//! Error types for the hash-pinned model store and ONNX session adapter.

use std::path::PathBuf;

use bird_core::ModelId;
use thiserror::Error;

/// Errors returned by [`crate::ModelStore`] and [`crate::ModelSession`].
#[derive(Debug, Error)]
pub enum ModelError {
    /// A required model file is missing from the model store.
    #[error("model {id:?} is missing at {path}")]
    Missing {
        /// Identifier of the missing model.
        id: ModelId,
        /// Expected path in the model store.
        path: PathBuf,
    },

    /// A model file's SHA-256 digest does not match the pinned manifest hash.
    #[error("SHA-256 mismatch for {id:?}: expected {expected}, got {actual}")]
    HashMismatch {
        /// Identifier of the mismatched model.
        id: ModelId,
        /// Pinned lowercase hex SHA-256 digest.
        expected: String,
        /// Computed lowercase hex SHA-256 digest.
        actual: String,
    },

    /// An ONNX model produced invalid output (wrong shape or non-finite value).
    #[error("invalid model output: {0}")]
    InvalidOutput(String),

    /// An ONNX model has an unsupported signature or input tile geometry.
    #[error("invalid model input: {0}")]
    InvalidInput(String),

    /// ONNX Runtime returned an error during session creation or inference.
    #[error("ONNX Runtime error: {0}")]
    Runtime(String),

    /// Inference was cancelled by the caller before completion.
    #[error("model inference cancelled")]
    Cancelled,

    /// Underlying filesystem error.
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}
