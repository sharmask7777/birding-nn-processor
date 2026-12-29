#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Fixture/darktable-gated test verifying a generated linear DNG opens in darktable-cli.

use std::process::Command;

use bird_core::ImageDims;
use bird_dng::{LinearDng, write_linear_dng_atomic};
use bird_raw::RawMetadata;

#[test]
#[ignore = "requires darktable-cli installed (set DARKTABLE_CLI if non-default)"]
fn darktable_opens_synthetic_linear_dng() {
    let dt = std::env::var("DARKTABLE_CLI")
        .unwrap_or_else(|_| "/Applications/darktable.app/Contents/MacOS/darktable-cli".to_owned());
    let dir = tempfile::tempdir().expect("tempdir");
    let configdir = dir.path().join("dt-config");
    std::fs::create_dir_all(&configdir).expect("create configdir");
    let dng_path = dir.path().join("synth.linear.dng");
    let out_tif = dir.path().join("out.tif");

    let dims = ImageDims::new(64, 64).expect("dims");
    let meta = RawMetadata {
        make: "Canon".to_owned(),
        model: "Canon EOS R7".to_owned(),
        unique_camera_model: "Canon EOS R7".to_owned(),
        orientation: 1,
        datetime: Some("2026:12:28 12:00:00".to_owned()),
        color_matrix1: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
        color_matrix2: None,
        illuminant1: 21,
        illuminant2: None,
        as_shot_neutral: [0.5, 1.0, 0.6],
        extra_exif: None,
    };
    let rgb = vec![16_384u16; 64 * 64 * 3];
    let dng = LinearDng {
        rgb: &rgb,
        dims,
        metadata: &meta,
        software: "birdproc-test",
    };
    write_linear_dng_atomic(&dng_path, &dng, false).expect("write dng");

    let status = Command::new(&dt)
        .arg(&dng_path)
        .arg(&out_tif)
        .arg("--core")
        .arg("--configdir")
        .arg(&configdir)
        .status()
        .expect("run darktable-cli");
    assert!(status.success(), "darktable-cli failed with {status}");
    assert!(out_tif.exists());
}
