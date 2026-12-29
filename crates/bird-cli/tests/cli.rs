//! Integration tests for the `birdproc` CLI.

#![forbid(unsafe_code)]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::fs;
use std::path::Path;

use assert_cmd::Command;
use bird_core::{ImageDims, TiffCompression};
use bird_io::{ImageMetadata, Rgb16Image, write_tiff_rgb16_atomic};
use predicates::prelude::*;

fn birdproc() -> Command {
    Command::cargo_bin("birdproc").unwrap()
}

fn write_tiny_tiff(path: &Path) {
    let dims = ImageDims::new(4, 4).unwrap();
    let img = Rgb16Image {
        dims,
        pixels: vec![32768u16; 4 * 4 * 3],
    };
    let meta = ImageMetadata::default();
    let _ = write_tiff_rgb16_atomic(path, &img, Some(&meta), TiffCompression::None, true).unwrap();
}

#[test]
fn help_lists_commands_and_options() {
    birdproc()
        .arg("--help")
        .assert()
        .success()
        .stdout(predicate::str::contains("models"))
        .stdout(predicate::str::contains("presets"))
        .stdout(predicate::str::contains("doctor"))
        .stdout(predicate::str::contains("finish"));

    birdproc()
        .args(["finish", "--help"])
        .assert()
        .success()
        .stdout(predicate::str::contains("--mask-feather"))
        .stdout(predicate::str::contains("--skip-existing"))
        .stdout(predicate::str::contains("--dry-run"))
        .stdout(predicate::str::contains("--from-sidecar"))
        .stdout(predicate::str::contains("--compression"));
}

#[test]
fn finish_refuses_existing_output_without_overwrite() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("in.tif");
    let output = dir.path().join("out.tif");
    write_tiny_tiff(&input);
    fs::write(&output, b"keep").unwrap();

    birdproc()
        .args(["finish", "--input"])
        .arg(&input)
        .arg("--output")
        .arg(&output)
        .assert()
        .code(2)
        .stderr(predicate::str::contains("overwrite"));

    assert_eq!(fs::read(&output).unwrap(), b"keep");
}

#[test]
fn finish_refuses_input_equal_to_output() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("x.tif");
    write_tiny_tiff(&input);

    birdproc()
        .args(["finish", "--input"])
        .arg(&input)
        .arg("--output")
        .arg(&input)
        .arg("--overwrite")
        .assert()
        .code(2)
        .stderr(predicate::str::contains("same file"));
}

#[test]
fn rescue_preset_without_flag_is_rejected_before_model_lookup() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("in.tif");
    let output = dir.path().join("out.tif");
    write_tiny_tiff(&input);

    birdproc()
        .args(["finish", "--input"])
        .arg(&input)
        .arg("--output")
        .arg(&output)
        .args(["--preset", "rescue", "--model-dir"])
        .arg(dir.path().join("missing-models"))
        .assert()
        .code(2)
        .stderr(predicate::str::contains("allow_generative"));
}

#[test]
fn models_verify_empty_dir_exits_3() {
    let dir = tempfile::tempdir().unwrap();
    birdproc()
        .args(["models", "verify", "--model-dir"])
        .arg(dir.path())
        .assert()
        .code(3);

    birdproc()
        .args(["models", "verify", "--workflow", "finish", "--model-dir"])
        .arg(dir.path())
        .assert()
        .code(3);

    birdproc()
        .args(["models", "verify", "--model", "realplksr_x2", "--model-dir"])
        .arg(dir.path())
        .assert()
        .code(3);
}

#[test]
fn invalid_preset_toml_exits_2() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("in.tif");
    let preset = dir.path().join("bad.toml");
    write_tiny_tiff(&input);
    fs::write(&preset, "not = [valid toml").unwrap();

    birdproc()
        .args(["finish", "--input"])
        .arg(&input)
        .arg("--preset-file")
        .arg(&preset)
        .assert()
        .code(2);
}

#[test]
fn unknown_cli_flag_exits_2() {
    birdproc().arg("--no-such-flag").assert().code(2);
}

#[test]
fn jpeg_format_with_tif_extension_or_deflate_exits_2() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("in.tif");
    write_tiny_tiff(&input);

    birdproc()
        .args(["finish", "--input"])
        .arg(&input)
        .arg("--output")
        .arg(dir.path().join("out.tif"))
        .args(["--format", "jpeg"])
        .assert()
        .code(2);

    birdproc()
        .args(["finish", "--input"])
        .arg(&input)
        .arg("--output")
        .arg(dir.path().join("out.jpg"))
        .args(["--format", "jpeg", "--compression", "deflate"])
        .assert()
        .code(2);
}

#[test]
fn model_mode_mismatch_suggests_rescue_preset() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("in.tif");
    write_tiny_tiff(&input);

    birdproc()
        .args(["finish", "--input"])
        .arg(&input)
        .args(["--model", "bsrgan_x2"])
        .assert()
        .code(2)
        .stderr(predicate::str::contains("--preset rescue"));
}

#[test]
fn multi_input_with_output_file_and_duplicate_derived_names_exit_2() {
    let dir = tempfile::tempdir().unwrap();
    let a = dir.path().join("a.tif");
    let b = dir.path().join("b.tif");
    write_tiny_tiff(&a);
    write_tiny_tiff(&b);

    birdproc()
        .args(["finish", "--input"])
        .arg(&a)
        .args(["--input"])
        .arg(&b)
        .arg("--output")
        .arg(dir.path().join("out.tif"))
        .assert()
        .code(2);

    let sub = dir.path().join("sub");
    fs::create_dir_all(&sub).unwrap();
    let a2 = sub.join("a.tif");
    write_tiny_tiff(&a2);

    birdproc()
        .args(["finish", "--input"])
        .arg(&a)
        .args(["--input"])
        .arg(&a2)
        .arg("--output-dir")
        .arg(dir.path().join("out"))
        .assert()
        .code(2);
}

#[test]
fn skip_existing_skips_present_but_rejects_same_input_output() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("in.tif");
    let output = dir.path().join("out.tif");
    write_tiny_tiff(&input);
    fs::write(&output, b"keep").unwrap();

    birdproc()
        .args(["finish", "--input"])
        .arg(&input)
        .arg("--output")
        .arg(&output)
        .arg("--skip-existing")
        .assert()
        .success()
        .stderr(predicate::str::contains("skipped=1"));

    assert_eq!(fs::read(&output).unwrap(), b"keep");

    birdproc()
        .args(["finish", "--input"])
        .arg(&input)
        .arg("--output")
        .arg(&input)
        .arg("--skip-existing")
        .assert()
        .code(2)
        .stderr(predicate::str::contains("same file"));
}

#[test]
fn dry_run_creates_no_files() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("in.tif");
    let out_dir = dir.path().join("out");
    fs::create_dir_all(&out_dir).unwrap();
    write_tiny_tiff(&input);

    birdproc()
        .args(["finish", "--input"])
        .arg(&input)
        .arg("--output-dir")
        .arg(&out_dir)
        .args(["--dry-run", "--json"])
        .assert()
        .success()
        .stdout(predicate::str::contains("\"status\": \"dry_run\""));

    assert_eq!(fs::read_dir(&out_dir).unwrap().count(), 0);
}

#[test]
fn from_sidecar_validation_rules() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("in.tif");
    write_tiny_tiff(&input);

    let wrong_wf = dir.path().join("prepare.birdproc.json");
    fs::write(
        &wrong_wf,
        r#"{"schema_version":1,"workflow":"prepare","resolved_config":{}}"#,
    )
    .unwrap();
    birdproc()
        .args(["finish", "--input"])
        .arg(&input)
        .arg("--from-sidecar")
        .arg(&wrong_wf)
        .assert()
        .code(2);

    let preset_file = dir.path().join("p.toml");
    fs::write(&preset_file, "").unwrap();
    birdproc()
        .args(["finish", "--input"])
        .arg(&input)
        .arg("--from-sidecar")
        .arg(&wrong_wf)
        .arg("--preset-file")
        .arg(&preset_file)
        .assert()
        .code(2);

    let with_mask = dir.path().join("mask.birdproc.json");
    let cfg = serde_json::json!({
        "schema_version": 1,
        "mode": "faithful",
        "upscale_model": "realplksr_x2",
        "overlap": 32,
        "detail": { "amount": 20, "radius_centipx": 80, "threshold": 2 },
        "mask": { "strength": 80, "feather_centipx": 100 },
        "output": { "format": "tiff16" }
    });
    let sidecar = serde_json::json!({
        "schema_version": 1,
        "workflow": "finish",
        "mask_name": "bird.png",
        "resolved_config": cfg
    });
    fs::write(&with_mask, serde_json::to_string(&sidecar).unwrap()).unwrap();
    birdproc()
        .args(["finish", "--input"])
        .arg(&input)
        .arg("--from-sidecar")
        .arg(&with_mask)
        .assert()
        .code(2)
        .stderr(predicate::str::contains("--mask"));
}

#[test]
fn presets_and_doctor_succeed() {
    birdproc()
        .args(["presets", "list", "--json"])
        .assert()
        .success()
        .stdout(predicate::str::contains("faithful"))
        .stdout(predicate::str::contains("rescue"));

    birdproc()
        .args(["presets", "show", "faithful"])
        .assert()
        .success()
        .stdout(predicate::str::contains("realplksr_x2"));

    let dir = tempfile::tempdir().unwrap();
    birdproc()
        .args(["doctor", "--model-dir"])
        .arg(dir.path())
        .arg("--json")
        .assert()
        .success()
        .stdout(predicate::str::contains("models_total"));
}

#[test]
#[ignore = "requires BIRDPROC_TEST_MODEL_DIR with imported models"]
fn finish_real_inference_smoke() {
    let model_dir = std::env::var_os("BIRDPROC_TEST_MODEL_DIR").unwrap();
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("in.tif");
    let output = dir.path().join("out.tif");
    write_tiny_tiff(&input);

    birdproc()
        .args(["finish", "--input"])
        .arg(&input)
        .arg("--output")
        .arg(&output)
        .arg("--model-dir")
        .arg(model_dir)
        .assert()
        .success();

    let sidecar_path = dir.path().join("out.tif.birdproc.json");
    let sidecar: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(sidecar_path).unwrap()).unwrap();
    assert_eq!(sidecar["workflow"], "finish");
    assert_eq!(sidecar["schema_version"], 1);
    assert!(sidecar["metadata_preserved"].is_boolean());
    assert!(sidecar["execution_provider"] == "coreml" || sidecar["execution_provider"] == "cpu");
}

#[test]
fn finish_dry_run_jpeg_input_warns_lossy_source() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("in.jpg");
    let output = dir.path().join("out.tif");
    let dims = bird_core::ImageDims::new(16, 12).unwrap();
    let img = bird_io::Rgb16Image::filled(dims, [10_000, 20_000, 30_000]).unwrap();
    bird_io::write_jpeg_rgb8_atomic(&input, &img, None, 95, true).unwrap();

    let assert = birdproc()
        .args(["finish", "--input"])
        .arg(&input)
        .arg("--output")
        .arg(&output)
        .args(["--dry-run", "--json"])
        .assert()
        .success();

    let stdout = String::from_utf8(assert.get_output().stdout.clone()).unwrap();
    let env: serde_json::Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(env["succeeded"], 1);
    assert_eq!(env["items"][0]["status"], "dry_run");
    assert_eq!(env["items"][0]["input_dims"], serde_json::json!([16, 12]));
    assert_eq!(env["items"][0]["output_dims"], serde_json::json!([32, 24]));
    let warnings = env["items"][0]["warnings"].as_array().unwrap();
    assert!(warnings.iter().any(|w| {
        w.as_str() == Some("lossy 8-bit JPEG source; upscaling may amplify compression artefacts")
    }));
}
