//! Checked crop rectangles and output-dimension calculation.

use serde::{Deserialize, Serialize};

use crate::{CoreError, ImageDims};

/// Axis-aligned crop rectangle in source pixel coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CropRect {
    /// Left offset in source pixels.
    pub x: u32,
    /// Top offset in source pixels.
    pub y: u32,
    /// Width in source pixels (must be `>= 1`).
    pub width: u32,
    /// Height in source pixels (must be `>= 1`).
    pub height: u32,
}

impl CropRect {
    /// Validates that the crop is non-empty and lies completely within `input`.
    ///
    /// # Errors
    /// Returns [`CoreError::CropOutOfBounds`] if `width == 0`, `height == 0`,
    /// or `x + width > input.width()` / `y + height > input.height()`.
    pub fn validate_within(self, input: ImageDims) -> Result<Self, CoreError> {
        if self.width == 0 || self.height == 0 {
            return Err(CoreError::CropOutOfBounds);
        }
        let x_end = u64::from(self.x) + u64::from(self.width);
        let y_end = u64::from(self.y) + u64::from(self.height);
        if x_end > u64::from(input.width()) || y_end > u64::from(input.height()) {
            return Err(CoreError::CropOutOfBounds);
        }
        Ok(self)
    }

    /// Computes checked output dimensions after multiplying by `scale`.
    ///
    /// # Errors
    /// Returns [`CoreError::ArithmeticOverflow`] if a scaled dimension overflows `u32`,
    /// or [`CoreError::ZeroDimension`] if either dimension is zero.
    pub fn scaled_dims(self, scale: u32) -> Result<ImageDims, CoreError> {
        let w = self
            .width
            .checked_mul(scale)
            .ok_or(CoreError::ArithmeticOverflow)?;
        let h = self
            .height
            .checked_mul(scale)
            .ok_or(CoreError::ArithmeticOverflow)?;
        ImageDims::new(w, h)
    }
}
