#![forbid(unsafe_code)]
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]
//! Pure, I/O-free core for Birdproc.

pub mod bayer_index;
pub mod blend;
pub mod cancel;
pub mod config;
pub mod crop;
pub mod error;
pub mod geometry;
pub mod image;
#[cfg(kani)]
mod kani_proofs;
pub mod model;
pub mod prepare;

pub use bayer_index::{mirror_index, quad_nchw_index, quad_to_sensor_index};

pub use blend::{axis_weights, checked_weight_sum, mask_alpha, tile_weight};
pub use cancel::CancelToken;
pub use config::{
    DetailConfig, FINISH_SCHEMA_VERSION, FinishConfig, MaskConfig, OutputConfig, OutputFormat,
    RunPolicy, TiffCompression, ValidatedFinish, parse_centipx, validate_finish,
    validate_finish_fields,
};
pub use crop::CropRect;
pub use error::CoreError;
pub use geometry::{
    AxisSpan, ImageDims, MAX_OUTPUT_PIXELS, MAX_SOURCE_PIXELS, TileSpan, axis_spans, tile_spans,
};
pub use image::FloatImage;
pub use model::{Mode, ModelId, UpscaleModel};
pub use prepare::{
    DEFAULT_PREPARE_OVERLAP, MAX_PREPARE_OVERLAP, MIN_PREPARE_OVERLAP, PREPARE_SCHEMA_VERSION,
    PrepareConfig, PrepareOutput, ValidatedPrepare, validate_prepare,
};
