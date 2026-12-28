//! Error types for the pure `bird-core` crate.

use thiserror::Error;

/// Errors returned by `bird-core` geometry, validation, and allocation routines.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum CoreError {
    /// An image or crop dimension was zero.
    #[error("dimension must be greater than zero")]
    ZeroDimension,
    /// A tile size was zero.
    #[error("tile size must be greater than zero")]
    InvalidTile,
    /// A tile overlap was greater than or equal to the tile size.
    #[error("overlap must be strictly less than tile size")]
    InvalidOverlap,
    /// Checked integer arithmetic overflowed.
    #[error("integer arithmetic overflow")]
    ArithmeticOverflow,
    /// Memory allocation for an image buffer failed.
    #[error("out of memory while allocating image buffer")]
    OutOfMemory,
    /// A requested crop rectangle extended outside the source image.
    #[error("crop rectangle is out of bounds")]
    CropOutOfBounds,
    /// Configuration or policy validation failed.
    #[error("invalid configuration: {0}")]
    InvalidConfig(String),
    /// Source image pixel count exceeded [`crate::MAX_SOURCE_PIXELS`].
    #[error("source image exceeds maximum allowed pixel budget")]
    SourceBudgetExceeded,
    /// Output image pixel count exceeded [`crate::MAX_OUTPUT_PIXELS`].
    #[error("output image exceeds maximum allowed pixel budget")]
    OutputBudgetExceeded,
}
