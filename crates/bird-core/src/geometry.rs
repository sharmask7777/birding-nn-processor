//! Checked image dimensions and row-major tile span planning.

use std::num::NonZeroU32;

use crate::CoreError;

/// Maximum permitted source image pixel count (50 MP).
pub const MAX_SOURCE_PIXELS: u64 = 50_000_000;

/// Maximum permitted output image pixel count (100 MP).
pub const MAX_OUTPUT_PIXELS: u64 = 100_000_000;

/// Non-zero 2D image dimensions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ImageDims {
    width: NonZeroU32,
    height: NonZeroU32,
}

impl ImageDims {
    /// Creates new non-zero image dimensions.
    ///
    /// # Errors
    ///
    /// Returns [`CoreError::ZeroDimension`] if `width` or `height` is zero.
    pub const fn new(width: u32, height: u32) -> Result<Self, CoreError> {
        let (Some(width), Some(height)) = (NonZeroU32::new(width), NonZeroU32::new(height)) else {
            return Err(CoreError::ZeroDimension);
        };
        Ok(Self { width, height })
    }

    /// Returns the image width in pixels.
    pub const fn width(self) -> u32 {
        self.width.get()
    }

    /// Returns the image height in pixels.
    pub const fn height(self) -> u32 {
        self.height.get()
    }

    /// Returns the total pixel count (`width * height`) as a `u64`.
    pub fn pixel_count(self) -> u64 {
        u64::from(self.width.get()) * u64::from(self.height.get())
    }
}

/// A 1D half-open span `[start, start + len)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct AxisSpan {
    /// Inclusive starting coordinate.
    pub start: u32,
    /// Span length in pixels (always positive when returned by [`axis_spans`]).
    pub len: u32,
}

/// A 2D tile rectangle within an image.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TileSpan {
    /// Inclusive starting x coordinate.
    pub x: u32,
    /// Inclusive starting y coordinate.
    pub y: u32,
    /// Tile width in pixels.
    pub width: u32,
    /// Tile height in pixels.
    pub height: u32,
}

/// Computes covering 1D tile spans along an axis of length `extent`.
///
/// If `extent <= tile`, a single span `(0, extent)` is returned. Otherwise, with
/// `step = tile - overlap`, spans `(start, tile)` are emitted for `start = 0, step, ...`
/// while `start + tile < extent`, followed by a final edge span `(extent - tile, tile)`.
///
/// # Errors
///
/// Returns [`CoreError::ZeroDimension`] if `extent == 0`, [`CoreError::InvalidTile`] if
/// `tile == 0`, [`CoreError::InvalidOverlap`] if `overlap >= tile`, or
/// [`CoreError::ArithmeticOverflow`] if a coordinate cannot fit in `u32`.
pub fn axis_spans(extent: u32, tile: u32, overlap: u32) -> Result<Vec<AxisSpan>, CoreError> {
    if extent == 0 {
        return Err(CoreError::ZeroDimension);
    }
    if tile == 0 {
        return Err(CoreError::InvalidTile);
    }
    if overlap >= tile {
        return Err(CoreError::InvalidOverlap);
    }

    if extent <= tile {
        return Ok(vec![AxisSpan {
            start: 0,
            len: extent,
        }]);
    }

    let extent64 = u64::from(extent);
    let tile64 = u64::from(tile);
    let step64 = tile64 - u64::from(overlap);

    let mut spans = Vec::new();
    let mut start64: u64 = 0;

    while start64
        .checked_add(tile64)
        .ok_or(CoreError::ArithmeticOverflow)?
        < extent64
    {
        let start = u32::try_from(start64).map_err(|_| CoreError::ArithmeticOverflow)?;
        spans.push(AxisSpan { start, len: tile });
        start64 = start64
            .checked_add(step64)
            .ok_or(CoreError::ArithmeticOverflow)?;
    }

    let edge_start64 = extent64
        .checked_sub(tile64)
        .ok_or(CoreError::ArithmeticOverflow)?;
    let edge_start = u32::try_from(edge_start64).map_err(|_| CoreError::ArithmeticOverflow)?;
    spans.push(AxisSpan {
        start: edge_start,
        len: tile,
    });

    Ok(spans)
}

/// Computes covering 2D tile spans in row-major order (`y` outer, `x` inner).
///
/// # Errors
///
/// Returns an error if [`axis_spans`] fails for either axis or if the total tile count
/// overflows `usize`.
pub fn tile_spans(image: ImageDims, tile: u32, overlap: u32) -> Result<Vec<TileSpan>, CoreError> {
    let x_spans = axis_spans(image.width(), tile, overlap)?;
    let y_spans = axis_spans(image.height(), tile, overlap)?;

    let count = x_spans
        .len()
        .checked_mul(y_spans.len())
        .ok_or(CoreError::ArithmeticOverflow)?;
    let mut out = Vec::new();
    out.try_reserve_exact(count)
        .map_err(|_| CoreError::OutOfMemory)?;

    for ys in &y_spans {
        for xs in &x_spans {
            out.push(TileSpan {
                x: xs.start,
                y: ys.start,
                width: xs.len,
                height: ys.len,
            });
        }
    }

    Ok(out)
}
