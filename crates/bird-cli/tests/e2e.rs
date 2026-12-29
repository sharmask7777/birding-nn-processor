//! End-to-end CLI and workflow UAT tests for `birdproc`.
//!
//! Fast non-model tests run in default `cargo test`; real CoreML/ONNX batch
//! tests run when `BIRDPROC_TEST_MODEL_DIR` is set (`cargo test -- --ignored`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::Path;

use assert_cmd::Command;
use bird_core::{ImageDims, TiffCompression};
use bird_io::{Rgb16Image, write_tiff_rgb16_atomic};
use predicates::prelude::*;

fn birdproc() -> Command {
    Command::cargo_bin("birdproc").unwrap()
}

fn write_tiny_tiff(path: &Path) {
    let img = Rgb16Image::filled(ImageDims::new(64, 48).unwrap(), [12000, 24000, 36000]).unwrap();
    write_tiff_rgb16_atomic(path, &img, None, TiffCompression::None, true).unwrap();
}

#[test]
fn e2e_presets_and_doctor_json_outputs_are_valid() {
    let presets_out = birdproc()
        .args(["presets", "list", "--json"])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let presets_json: serde_json::Value = serde_json::from_slice(&presets_out).unwrap();
    assert!(presets_json.is_array());

    let doctor_out = birdproc()
        .args(["doctor", "--json"])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let doctor_json: serde_json::Value = serde_json::from_slice(&doctor_out).unwrap();
    assert!(doctor_json.get("coreml_available").is_some());
    assert!(doctor_json.get("models_installed").is_some());
    assert!(doctor_json.get("models_total").is_some());
}

#[test]
fn e2e_finish_dry_run_and_policy_guards() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("bird.tif");
    write_tiny_tiff(&input);
    let out_dir = dir.path().join("out");
    std::fs::create_dir_all(&out_dir).unwrap();

    // Faithful dry-run produces no output files and clean JSON on stdout
    let out = birdproc()
        .args([
            "finish",
            "--input",
            input.to_str().unwrap(),
            "--output-dir",
            out_dir.to_str().unwrap(),
            "--dry-run",
            "--json",
        ])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let parsed: serde_json::Value = serde_json::from_slice(&out).unwrap();
    assert_eq!(parsed["succeeded"], 1);
    assert_eq!(parsed["failed"], 0);
    assert!(!out_dir.join("bird_x2.tif").exists());

    // Rescue without --allow-generative is rejected with exit 2
    birdproc()
        .args([
            "finish",
            "--input",
            input.to_str().unwrap(),
            "--output-dir",
            out_dir.to_str().unwrap(),
            "--preset",
            "rescue",
        ])
        .assert()
        .code(2)
        .stderr(predicate::str::contains("allow_generative"));
}

#[test]
fn e2e_finish_crop_mask_deflate_dry_run() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("bird_full.tif");
    write_tiny_tiff(&input);

    // Build a matching 64x48 mask file accepted by bird-io::read_mask (TIFF or PNG).
    let mask_path = dir.path().join("center_mask.tif");
    write_tiny_tiff(&mask_path);

    let out_dir = dir.path().join("out");
    std::fs::create_dir_all(&out_dir).unwrap();

    let out = birdproc()
        .args([
            "finish",
            "--input",
            input.to_str().unwrap(),
            "--output-dir",
            out_dir.to_str().unwrap(),
            "--crop",
            "8,6,48,36",
            "--mask",
            mask_path.to_str().unwrap(),
            "--compression",
            "deflate",
            "--dry-run",
            "--json",
        ])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let parsed: serde_json::Value = serde_json::from_slice(&out).unwrap();
    assert_eq!(parsed["succeeded"], 1);
    assert_eq!(parsed["failed"], 0);
    assert!(!out_dir.join("bird_full_x2.tif").exists());
}

#[test]
#[ignore = "requires BIRDPROC_TEST_MODEL_DIR with imported ONNX models"]
fn e2e_real_batch_finish_sidecar_replay_and_skip_existing() {
    let model_dir = std::env::var("BIRDPROC_TEST_MODEL_DIR").unwrap();
    let dir = tempfile::tempdir().unwrap();
    let tiff_in = dir.path().join("one.tif");
    write_tiny_tiff(&tiff_in);

    // Build a tiny RGB JPEG alongside the TIFF to test mixed-format batching
    let jpg_in = dir.path().join("two.jpg");
    let jpg_img =
        Rgb16Image::filled(ImageDims::new(64, 48).unwrap(), [25700, 35980, 46260]).unwrap();
    bird_io::write_jpeg_rgb8_atomic(&jpg_in, &jpg_img, None, 95, true).unwrap();

    let out_dir = dir.path().join("out");
    std::fs::create_dir_all(&out_dir).unwrap();
    std::fs::create_dir_all(&out_dir).unwrap();

    // 1. Mixed TIFF + JPEG batch with Deflate compression (tests OnceLock env singleton too!)
    let batch_out = birdproc()
        .args([
            "finish",
            "--input",
            tiff_in.to_str().unwrap(),
            "--input",
            jpg_in.to_str().unwrap(),
            "--output-dir",
            out_dir.to_str().unwrap(),
            "--preset",
            "faithful",
            "--compression",
            "deflate",
            "--ep",
            "auto",
            "--model-dir",
            &model_dir,
            "--json",
        ])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let summary: serde_json::Value = serde_json::from_slice(&batch_out).unwrap();
    assert_eq!(summary["succeeded"], 2);
    assert_eq!(summary["failed"], 0);
    assert!(out_dir.join("one_x2.tif").exists());
    assert!(out_dir.join("two_x2.tif").exists());

    // 2. --skip-existing resumes cleanly with 0 failures and 2 skipped
    let skip_out = birdproc()
        .args([
            "finish",
            "--input",
            tiff_in.to_str().unwrap(),
            "--input",
            jpg_in.to_str().unwrap(),
            "--output-dir",
            out_dir.to_str().unwrap(),
            "--skip-existing",
            "--model-dir",
            &model_dir,
            "--json",
        ])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let skip_summary: serde_json::Value = serde_json::from_slice(&skip_out).unwrap();
    assert_eq!(skip_summary["skipped"], 2);
    assert_eq!(skip_summary["failed"], 0);

    // 3. --from-sidecar replays the recipe cleanly without clobbering
    let sidecar_path = out_dir.join("one_x2.tif.birdproc.json");
    let replay_out = dir.path().join("replay.tif");
    birdproc()
        .args([
            "finish",
            "--input",
            tiff_in.to_str().unwrap(),
            "--output",
            replay_out.to_str().unwrap(),
            "--from-sidecar",
            sidecar_path.to_str().unwrap(),
            "--model-dir",
            &model_dir,
        ])
        .assert()
        .success();
    assert!(replay_out.exists());
    assert!(dir.path().join("replay.tif.birdproc.json").exists());
}
