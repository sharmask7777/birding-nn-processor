//! Unit and fixture-gated tests for EOS R7 CR3 decoding and Bayer normalization.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::Path;

use bird_core::ImageDims;
use bird_raw::{
    BayerFrame, CfaPattern, RawError, RawMetadata, decode_supported_raw, normalize_to_rggb,
    validate_raw_metadata,
};

fn sample_4x4() -> Vec<u16> {
    (0..16u16).collect()
}

fn valid_frame() -> BayerFrame {
    BayerFrame {
        dims: ImageDims::new(4, 4).unwrap(),
        cfa: CfaPattern::Rggb,
        samples: sample_4x4(),
        black: [512, 512, 512, 512],
        white: 16383,
        metadata: RawMetadata {
            make: "Canon".to_owned(),
            model: "Canon EOS R7".to_owned(),
            unique_camera_model: "Canon EOS R7".to_owned(),
            orientation: 1,
            datetime: None,
            color_matrix1: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            color_matrix2: None,
            illuminant1: 21,
            illuminant2: None,
            as_shot_neutral: [0.5, 1.0, 0.7],
            extra_exif: None,
        },
        is_c_raw: false,
    }
}

#[test]
fn normalize_grbg_4x4_to_rggb_2x4() {
    let dims = ImageDims::new(4, 4).unwrap();
    let (out, out_dims, black) =
        normalize_to_rggb(&sample_4x4(), dims, CfaPattern::Grbg, [10, 20, 30, 40]).unwrap();
    assert_eq!((out_dims.width(), out_dims.height()), (2, 4));
    assert_eq!(out, vec![1, 2, 5, 6, 9, 10, 13, 14]);
    assert_eq!(black, [20, 10, 40, 30]);
}

#[test]
fn normalize_gbrg_4x4_to_rggb_4x2() {
    let dims = ImageDims::new(4, 4).unwrap();
    let (out, out_dims, black) =
        normalize_to_rggb(&sample_4x4(), dims, CfaPattern::Gbrg, [10, 20, 30, 40]).unwrap();
    assert_eq!((out_dims.width(), out_dims.height()), (4, 2));
    assert_eq!(out, vec![4, 5, 6, 7, 8, 9, 10, 11]);
    assert_eq!(black, [30, 40, 10, 20]);
}

#[test]
fn normalize_bggr_4x4_to_rggb_2x2() {
    let dims = ImageDims::new(4, 4).unwrap();
    let (out, out_dims, black) =
        normalize_to_rggb(&sample_4x4(), dims, CfaPattern::Bggr, [10, 20, 30, 40]).unwrap();
    assert_eq!((out_dims.width(), out_dims.height()), (2, 2));
    assert_eq!(out, vec![5, 6, 9, 10]);
    assert_eq!(black, [40, 30, 20, 10]);
}

#[test]
fn normalize_rggb_4x4_stays_4x4() {
    let dims = ImageDims::new(4, 4).unwrap();
    let src = sample_4x4();
    let (out, out_dims, black) =
        normalize_to_rggb(&src, dims, CfaPattern::Rggb, [10, 20, 30, 40]).unwrap();
    assert_eq!((out_dims.width(), out_dims.height()), (4, 4));
    assert_eq!(out, src);
    assert_eq!(black, [10, 20, 30, 40]);
}

#[test]
fn validate_accepts_valid_r7_frame() {
    assert!(validate_raw_metadata(&valid_frame()).is_ok());
}

#[test]
fn validate_rejects_unsupported_camera() {
    let mut f = valid_frame();
    f.metadata.model = "Canon EOS R5".to_owned();
    assert!(matches!(
        validate_raw_metadata(&f),
        Err(RawError::UnsupportedCamera { .. })
    ));
}

#[test]
fn validate_rejects_craw() {
    let mut f = valid_frame();
    f.is_c_raw = true;
    assert!(matches!(
        validate_raw_metadata(&f),
        Err(RawError::CrawNotSupported)
    ));
}

#[test]
fn validate_rejects_missing_color_matrix() {
    let mut f = valid_frame();
    f.metadata.color_matrix1 = [[0.0; 3]; 3];
    assert!(matches!(
        validate_raw_metadata(&f),
        Err(RawError::MissingColorMatrix)
    ));
}

#[test]
fn validate_rejects_non_finite_color_matrix() {
    let mut f = valid_frame();
    f.metadata.color_matrix1[1][2] = f32::NAN;
    assert!(matches!(
        validate_raw_metadata(&f),
        Err(RawError::InvalidMetadata(_))
    ));
}

#[test]
fn validate_rejects_bad_as_shot_neutral() {
    let mut f = valid_frame();
    f.metadata.as_shot_neutral = [0.0, 1.0, 0.7];
    assert!(matches!(
        validate_raw_metadata(&f),
        Err(RawError::InvalidMetadata(_))
    ));

    let mut f2 = valid_frame();
    f2.metadata.as_shot_neutral = [0.5, f32::INFINITY, 0.7];
    assert!(matches!(
        validate_raw_metadata(&f2),
        Err(RawError::InvalidMetadata(_))
    ));
}

#[test]
fn validate_rejects_white_le_black() {
    let mut f = valid_frame();
    f.white = 512;
    assert!(matches!(
        validate_raw_metadata(&f),
        Err(RawError::InvalidMetadata(_))
    ));
}

#[test]
fn validate_rejects_sample_length_mismatch() {
    let mut f = valid_frame();
    f.samples.pop();
    assert!(matches!(
        validate_raw_metadata(&f),
        Err(RawError::InvalidMetadata(_))
    ));
}

#[test]
#[ignore = "set BIRDPROC_TEST_CR3 to a full-RAW EOS R7 CR3"]
fn decodes_r7_full_raw() {
    let (frame, sha) =
        decode_supported_raw(Path::new(&std::env::var("BIRDPROC_TEST_CR3").unwrap())).unwrap();
    assert_eq!(frame.metadata.model, "Canon EOS R7");
    assert_eq!(frame.cfa, CfaPattern::Rggb);
    assert_eq!(frame.dims.width() % 2, 0);
    assert_eq!(frame.dims.height() % 2, 0);
    assert!(!frame.is_c_raw);
    assert_eq!(sha.len(), 64);
    assert_eq!(frame.samples.len() as u64, frame.dims.pixel_count());
}
