#![forbid(unsafe_code)]
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]
//! RAW (CR3) decoding and Bayer normalization for Birdproc.

pub mod bayer;
pub mod decode;
pub mod error;

pub use bayer::{
    ActiveAreaMode, BayerFrame, CAMERA_PROFILES, CameraProfile, CfaPattern, ExtraExif, RawMetadata,
    find_camera_profile, normalize_to_rggb, rggb_shift, validate_raw_metadata,
};
pub use decode::decode_supported_raw;
pub use error::RawError;
