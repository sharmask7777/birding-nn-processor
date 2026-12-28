//! Interleaved floating-point RGB image buffer.

use crate::{CoreError, ImageDims};

/// An RGB interleaved floating-point image buffer with `len() == 3 * dims.pixel_count()`.
#[derive(Debug, Clone, PartialEq)]
pub struct FloatImage {
    /// Image dimensions.
    pub dims: ImageDims,
    /// Interleaved RGB sample buffer.
    pub data: Vec<f32>,
}

impl FloatImage {
    /// Allocates a new `FloatImage` filled with `pixel` using fallible exact reservation.
    ///
    /// # Errors
    ///
    /// Returns [`CoreError::ArithmeticOverflow`] if `3 * dims.pixel_count()` overflows `usize`,
    /// or [`CoreError::OutOfMemory`] if allocation fails.
    pub fn filled(dims: ImageDims, pixel: [f32; 3]) -> Result<Self, CoreError> {
        let pixels =
            usize::try_from(dims.pixel_count()).map_err(|_| CoreError::ArithmeticOverflow)?;
        let len = pixels.checked_mul(3).ok_or(CoreError::ArithmeticOverflow)?;

        let mut data = Vec::new();
        data.try_reserve_exact(len)
            .map_err(|_| CoreError::OutOfMemory)?;

        for _ in 0..pixels {
            data.extend_from_slice(&pixel);
        }

        Ok(Self { dims, data })
    }
}
