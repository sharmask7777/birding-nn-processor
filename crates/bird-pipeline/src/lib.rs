#![forbid(unsafe_code)]
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]
//! Tiled upscaling, detail enhancement, and mask blending pipeline for Birdproc.

pub mod detail;
pub mod error;
pub mod finish;
pub mod mask;
pub mod prepare;
pub mod tiles;

pub use error::PipelineError;
pub use finish::finish_image;
pub use prepare::{
    DngEncoder, FrameDecoder, FrameDenoiser, PrepareReport, prepare_cr3, prepare_with_backend,
};
pub use tiles::{PipelineProgress, PipelineStage, TileUpscaler, upscale_tiled};
