//! Error types for linear DNG encoding and atomic persistence.

use thiserror::Error;

/// Errors returned by the linear DNG writer.
#[derive(Debug, Error)]
pub enum DngError {
    /// Invalid image layout or pixel buffer length mismatch.
    #[error("invalid DNG layout: {0}")]
    Layout(String),
    /// Target filesystem does not support atomic persistence or syncing.
    #[error("unsupported filesystem: {0}")]
    UnsupportedFilesystem(String),
    /// Destination path already exists and `overwrite` is false.
    #[error("output file already exists")]
    OutputExists,
    /// Underlying I/O error.
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    /// Metadata or tag encoding error.
    #[error("DNG encode error: {0}")]
    Encode(String),
}
