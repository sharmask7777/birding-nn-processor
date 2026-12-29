//! Error types for RAW decoding and metadata validation.

use bird_core::CoreError;
use thiserror::Error;

/// Errors returned while decoding or validating a RAW image.
#[derive(Debug, Error)]
pub enum RawError {
    /// File extension or container format is not supported.
    #[error("unsupported RAW format")]
    UnsupportedFormat,
    /// Camera make/model is not in the supported camera profile table.
    #[error("unsupported camera: {make} {model}")]
    UnsupportedCamera {
        /// Camera make reported by the file.
        make: String,
        /// Camera model reported by the file.
        model: String,
    },
    /// Canon C-RAW compressed frames are not supported in v1.
    #[error("C-RAW is not supported; use full uncompressed/lossless RAW")]
    CrawNotSupported,
    /// Required `ColorMatrix1` metadata is missing.
    #[error("missing required ColorMatrix1 metadata")]
    MissingColorMatrix,
    /// Metadata or sample buffer failed validation.
    #[error("invalid RAW metadata: {0}")]
    InvalidMetadata(String),
    /// Decoder returned an error.
    #[error("RAW decode failed: {0}")]
    Decode(String),
    /// Underlying I/O error.
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    /// Core geometry or invariant error.
    #[error("core error: {0}")]
    Core(#[from] CoreError),
}
