#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Integration tests for `birdproc prepare`.

use std::fs;

use assert_cmd::Command;
use predicates::prelude::*;
use tempfile::TempDir;

fn birdproc() -> Command {
    Command::cargo_bin("birdproc").unwrap()
}

#[test]
fn help_lists_prepare_subcommand() {
    birdproc()
        .arg("--help")
        .assert()
        .success()
        .stdout(predicate::str::contains("prepare"));
}

#[test]
fn prepare_rejects_finish_preset_with_exit_2() {
    let dir = TempDir::new().unwrap();
    let input = dir.path().join("IMG_0001.CR3");
    fs::write(&input, b"dummy").unwrap();
    let out_dir = dir.path().join("out");

    birdproc()
        .args([
            "prepare",
            "--input",
            input.to_str().unwrap(),
            "--output-dir",
            out_dir.to_str().unwrap(),
            "--preset",
            "faithful",
        ])
        .assert()
        .code(2)
        .stderr(predicate::str::contains("Finish preset"));
}

#[test]
fn prepare_rejects_finish_sidecar_with_exit_2() {
    let dir = TempDir::new().unwrap();
    let input = dir.path().join("IMG_0001.CR3");
    fs::write(&input, b"dummy").unwrap();
    let sidecar = dir.path().join("finish.birdproc.json");
    fs::write(&sidecar, r#"{"workflow":"finish"}"#).unwrap();
    let out_dir = dir.path().join("out");

    birdproc()
        .args([
            "prepare",
            "--input",
            input.to_str().unwrap(),
            "--output-dir",
            out_dir.to_str().unwrap(),
            "--from-sidecar",
            sidecar.to_str().unwrap(),
        ])
        .assert()
        .code(2);
}

#[test]
fn prepare_from_sidecar_and_preset_file_are_mutually_exclusive() {
    let dir = TempDir::new().unwrap();
    let input = dir.path().join("IMG_0001.CR3");
    let out_dir = dir.path().join("out");
    let sidecar = dir.path().join("s.json");
    let preset = dir.path().join("p.toml");

    birdproc()
        .args([
            "prepare",
            "--input",
            input.to_str().unwrap(),
            "--output-dir",
            out_dir.to_str().unwrap(),
            "--from-sidecar",
            sidecar.to_str().unwrap(),
            "--preset-file",
            preset.to_str().unwrap(),
        ])
        .assert()
        .code(2);
}

#[test]
fn prepare_rejects_invalid_overlap_before_creating_output_dir() {
    let dir = TempDir::new().unwrap();
    let input = dir.path().join("IMG_0001.CR3");
    fs::write(&input, b"dummy").unwrap();
    let out_dir = dir.path().join("does-not-exist");

    birdproc()
        .args([
            "prepare",
            "--input",
            input.to_str().unwrap(),
            "--output-dir",
            out_dir.to_str().unwrap(),
            "--overlap",
            "15",
        ])
        .assert()
        .code(2);

    assert!(!out_dir.exists());
}

#[test]
fn prepare_dry_run_does_not_create_output_dir_and_emits_json() {
    let dir = TempDir::new().unwrap();
    let input = dir.path().join("IMG_0001.CR3");
    fs::write(&input, b"dummy").unwrap();
    let out_dir = dir.path().join("out-dry");

    let assert = birdproc()
        .args([
            "prepare",
            "--input",
            input.to_str().unwrap(),
            "--output-dir",
            out_dir.to_str().unwrap(),
            "--dry-run",
            "--json",
        ])
        .assert()
        .success();

    assert!(!out_dir.exists());
    let stdout = String::from_utf8(assert.get_output().stdout.clone()).unwrap();
    let val: serde_json::Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(val["workflow"], "prepare");
    assert_eq!(val["succeeded"], 1);
    assert_eq!(val["failed"], 0);
    assert_eq!(val["items"][0]["status"], "dry_run");
}

#[test]
fn prepare_dry_run_with_existing_output_dir_succeeds() {
    let dir = TempDir::new().unwrap();
    let input = dir.path().join("IMG_0001.CR3");
    fs::write(&input, b"dummy").unwrap();
    let out_dir = dir.path().join("existing-out");
    fs::create_dir_all(&out_dir).unwrap();

    let assert = birdproc()
        .args([
            "prepare",
            "--input",
            input.to_str().unwrap(),
            "--output-dir",
            out_dir.to_str().unwrap(),
            "--dry-run",
            "--json",
        ])
        .assert()
        .success();

    let stdout = String::from_utf8(assert.get_output().stdout.clone()).unwrap();
    let val: serde_json::Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(val["workflow"], "prepare");
    assert_eq!(val["succeeded"], 1);
    assert_eq!(val["failed"], 0);
    assert_eq!(val["items"][0]["status"], "dry_run");
}

#[test]
fn prepare_existing_output_without_overwrite_exits_2() {
    let dir = TempDir::new().unwrap();
    let input = dir.path().join("IMG_0001.CR3");
    fs::write(&input, b"dummy").unwrap();
    let out_dir = dir.path().join("out");
    fs::create_dir_all(&out_dir).unwrap();
    let existing = out_dir.join("IMG_0001.linear.dng");
    fs::write(&existing, b"keep-me").unwrap();

    birdproc()
        .args([
            "prepare",
            "--input",
            input.to_str().unwrap(),
            "--output-dir",
            out_dir.to_str().unwrap(),
        ])
        .assert()
        .code(2);

    assert_eq!(fs::read(&existing).unwrap(), b"keep-me");
}
