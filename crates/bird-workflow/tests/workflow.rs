//! Unit and integration tests for `bird-workflow`.

#![allow(clippy::unwrap_used)]

use std::path::Path;

use bird_core::{
    FINISH_SCHEMA_VERSION, FinishConfig, Mode, OutputFormat, RunPolicy, TiffCompression,
    UpscaleModel, validate_finish_fields,
};
use bird_models::ExecutionProvider;
use bird_workflow::{
    BuiltinPreset, FinishOverrides, JobError, PrepareOverrides, PrepareRequest, PresetRef, Sidecar,
    build_finish_sidecar, derive_finish_output_path, load_recipe_from_sidecar,
    prepare::run_prepare, resolve_finish_config, write_sidecar_atomic,
};
use tempfile::tempdir;

#[test]
fn default_finish_config_is_faithful() {
    let (cfg, notice) = resolve_finish_config(None, None, &FinishOverrides::default()).unwrap();
    assert!(notice.is_none());
    assert_eq!(cfg.mode, Mode::Faithful);
    assert_eq!(cfg.upscale_model, UpscaleModel::RealPlkSrX2);
    assert!(validate_finish_fields(&cfg, RunPolicy::default()).is_ok());
}

#[test]
fn rescue_preset_without_opt_in_is_rejected() {
    let pref = PresetRef::Builtin(BuiltinPreset::Rescue);
    let (cfg, _) = resolve_finish_config(Some(&pref), None, &FinishOverrides::default()).unwrap();
    assert_eq!(cfg.mode, Mode::Rescue);
    assert_eq!(cfg.upscale_model, UpscaleModel::BsrGanX2);
    assert!(validate_finish_fields(&cfg, RunPolicy::default()).is_err());
}

#[test]
fn preset_file_and_overrides_precedence() {
    let dir = tempdir().unwrap();
    let preset_path = dir.path().join("custom.toml");
    let base = FinishConfig {
        overlap: 32,
        ..FinishConfig::faithful()
    };
    std::fs::write(&preset_path, toml::to_string_pretty(&base).unwrap()).unwrap();

    let overrides = FinishOverrides {
        detail_amount: Some(42),
        mask_feather: Some(800),
        compression: Some(TiffCompression::Deflate),
        ..FinishOverrides::default()
    };
    let (cfg, _) = resolve_finish_config(
        Some(&PresetRef::Builtin(BuiltinPreset::Rescue)),
        Some(&preset_path),
        &overrides,
    )
    .unwrap();

    // preset_file beats preset_ref
    assert_eq!(cfg.mode, Mode::Faithful);
    assert_eq!(cfg.overlap, 32);
    // overrides beat preset_file
    assert_eq!(cfg.detail.amount, 42);
    assert_eq!(cfg.mask.unwrap().feather_centipx, 800);
    assert_eq!(cfg.output.compression, TiffCompression::Deflate);
}

#[test]
fn derive_finish_output_path_extensions() {
    let tiff = derive_finish_output_path(
        Path::new("/in/robin.tif"),
        Path::new("/out"),
        UpscaleModel::RealPlkSrX2,
        OutputFormat::Tiff16,
    );
    assert_eq!(tiff, Path::new("/out/robin.birdproc-realplksr_x2.tif"));

    let jpeg = derive_finish_output_path(
        Path::new("/in/robin.tif"),
        Path::new("/out"),
        UpscaleModel::BsrGanX4,
        OutputFormat::Jpeg,
    );
    assert_eq!(jpeg, Path::new("/out/robin.birdproc-bsrgan_x4.jpg"));
}

#[test]
fn sidecar_round_trip_and_recipe_replay() {
    let dir = tempdir().unwrap();
    let out_path = dir.path().join("out.tif");
    let sidecar_path = dir.path().join("out.tif.birdproc.json");

    let cfg = FinishConfig::faithful();
    let sc = build_finish_sidecar(
        Path::new("/secret/dir/input.tif"),
        &out_path,
        "a".repeat(64),
        "b".repeat(64),
        Some(Path::new("/secret/mask.tif")),
        Some("c".repeat(64)),
        "realplksr_x2",
        "d".repeat(64),
        &cfg,
        RunPolicy {
            allow_generative: true,
            allow_4x: true,
            overwrite: true,
        },
        ExecutionProvider::Cpu,
        [100, 100],
        [200, 200],
        true,
        vec!["test warning".to_string()],
        123,
    );
    write_sidecar_atomic(&sidecar_path, &out_path, &sc, false).unwrap();

    let read_back = Sidecar::read_from(&sidecar_path).unwrap();
    assert_eq!(read_back.schema_version, FINISH_SCHEMA_VERSION);
    assert_eq!(read_back.input_name, "input.tif");
    assert_eq!(read_back.mask_name.as_deref(), Some("mask.tif"));
    assert!(read_back.metadata_preserved);
    assert_eq!(read_back.output_dims, [200, 200]);

    let recipe = load_recipe_from_sidecar(&sidecar_path).unwrap();
    assert_eq!(recipe.config.mode, Mode::Faithful);
    assert_eq!(recipe.mask_name.as_deref(), Some("mask.tif"));
}

#[test]
fn job_error_exit_codes() {
    assert_eq!(JobError::Usage("x".into()).exit_code(), 2);
    assert_eq!(JobError::Config("x".into()).exit_code(), 2);
    assert_eq!(JobError::Model("x".into()).exit_code(), 3);
    assert_eq!(JobError::Io("x".into()).exit_code(), 4);
    assert_eq!(
        JobError::SidecarFailed {
            output_path: "/tmp/a.tif".into(),
            message: "disk full".into(),
        }
        .exit_code(),
        4
    );
    assert_eq!(JobError::Cancelled.exit_code(), 5);
}

#[test]
fn run_prepare_passes_directory_to_preflight() {
    let dir = tempdir().unwrap();
    let input = dir.path().join("IMG_0001.CR3");
    std::fs::write(&input, b"dummy").unwrap();
    let out_dir = dir.path().join("out");
    std::fs::create_dir_all(&out_dir).unwrap();
    let empty_models = dir.path().join("models");
    std::fs::create_dir_all(&empty_models).unwrap();

    let req = PrepareRequest {
        input,
        output_dir: out_dir,
        preset_ref: None,
        preset_file: None,
        overrides: PrepareOverrides::default(),
        policy: RunPolicy::default(),
        execution_provider: ExecutionProvider::Cpu,
        model_dir: Some(empty_models),
    };
    let cancel = bird_core::CancelToken::new();
    let err = run_prepare(&req, &cancel, &mut |_| {}).unwrap_err();
    assert!(
        matches!(err, JobError::Model(_)),
        "expected prepare to pass preflight and fail at model lookup, got: {err:?}"
    );
}
