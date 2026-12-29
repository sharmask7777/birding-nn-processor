#![forbid(unsafe_code)]
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]
//! Validated TIFF/JPEG/mask I/O, path guards, and race-free atomic writes.

pub mod atomic;
pub mod error;
pub mod jpeg_io;
pub mod mask_io;
pub mod path_guard;
pub mod tiff_io;

pub use atomic::preflight_output;
pub use error::IoError;
pub use jpeg_io::{
    is_jpeg_path, read_finish_dims, read_finish_input, read_jpeg_dims, read_jpeg_rgb16,
    read_jpeg_rgb16_unhashed,
};
pub use mask_io::{GrayMask, read_mask};
pub use path_guard::resolve_output_path;
pub use tiff_io::{
    ImageMetadata, IoLimits, Rgb16Image, read_tiff_dims, read_tiff_rgb16, read_tiff_rgb16_unhashed,
    tiff_compression_supported, write_jpeg_rgb8_atomic, write_tiff_rgb16_atomic,
};
