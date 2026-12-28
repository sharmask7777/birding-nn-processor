#![forbid(unsafe_code)]
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]
//! Pure, I/O-free core for Birdproc.

pub mod cancel;
pub mod error;
pub mod geometry;
pub mod image;
#[cfg(kani)]
mod kani_proofs;

pub use cancel::CancelToken;
pub use error::CoreError;
pub use geometry::{
    AxisSpan, ImageDims, MAX_OUTPUT_PIXELS, MAX_SOURCE_PIXELS, TileSpan, axis_spans, tile_spans,
};
pub use image::FloatImage;
