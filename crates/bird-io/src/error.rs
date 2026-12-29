//! Error types for validated image I/O, path guards, and atomic writes.

use bird_core::CoreError;
use thiserror::Error;

/// Errors returned by `bird-io` operations.
#[derive(Debug, Error)]
pub enum IoError {
    /// ICC color profile is missing required properties or is not sRGB.
    #[error("unsupported color profile: {0}")]
    UnsupportedProfile(String),
    /// TIFF layout (bit depth, sample format, channels, alpha, IFDs, orientation) is unsupported.
    #[error("unsupported image layout: {0}")]
    UnsupportedLayout(String),
    /// Destination filesystem does not support atomic no-clobber persistence.
    #[error("unsupported filesystem: {0}")]
    UnsupportedFilesystem(String),
    /// Destination volume does not have enough free disk space.
    #[error("insufficient disk space: need {required} bytes, have {available} bytes")]
    InsufficientSpace {
        /// Estimated bytes required including headroom.
        required: u64,
        /// Available bytes reported by the filesystem.
        available: u64,
    },
    /// Requested TIFF compression mode is not supported by the encoder.
    #[error("unsupported TIFF compression: {0}")]
    UnsupportedCompression(String),
    /// Image pixel count exceeds the configured limit.
    #[error("image exceeds maximum allowed pixel count")]
    TooManyPixels,
    /// Output file already exists and `overwrite` is `false`.
    #[error("output file already exists")]
    OutputExists,
    /// Input and output refer to the same file.
    #[error("input and output must not refer to the same file")]
    SameInputOutput,
    /// Output path is empty or points to a directory.
    #[error("output path is invalid or refers to a directory")]
    OutputIsDirectory,
    /// Memory allocation for pixel buffer failed.
    #[error("out of memory allocating image buffer")]
    OutOfMemory,
    /// Core geometry or validation error.
    #[error("core error: {0}")]
    Core(#[from] CoreError),
    /// Underlying I/O error.
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}
