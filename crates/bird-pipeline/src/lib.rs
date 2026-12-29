#![forbid(unsafe_code)]
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]
//! Tiled upscaling, detail enhancement, and mask blending pipeline for Birdproc.

pub mod error;
pub mod tiles;

pub use error::PipelineError;
pub use tiles::{PipelineProgress, PipelineStage, TileUpscaler, upscale_tiled};
