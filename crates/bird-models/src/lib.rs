#![forbid(unsafe_code)]
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]
//! Hash-pinned ONNX model store and CoreML/CPU session adapter for Birdproc.

pub mod error;
pub mod manifest;
pub mod raw_contract;
pub mod raw_session;
pub mod session;
pub mod store;

pub use error::ModelError;
pub use manifest::{CoreMlFormat, MODEL_REGISTRY, ModelDescriptor, model_spec};
pub use raw_contract::{
    BAYER_ORIENTATION, EDGE_PAD, INPUT_KIND, MATCH_GAIN_MIN_LUMINANCE, OUTPUT_SCALE,
    RAW_INPUT_CHANNELS, RAW_OUTPUT_CHANNELS, RAW_QUAD_TILE, RAW_SENSOR_TILE, WB_NORM,
    apply_match_gain,
};
pub use raw_session::{RawDenoiseSession, RawTileEngine, run_frame_with_engine};
pub use session::{ExecutionProvider, ModelSession};
pub use store::{
    ImportReport, ModelState, ModelStatus, ModelStore, VerifiedModel, VerifyScope, WorkflowScope,
};

#[cfg(test)]
mod tests {
    use bird_core::{ModelId, UpscaleModel};

    use super::*;

    #[test]
    fn manifest_hashes_match_spec() {
        assert_eq!(
            model_spec(ModelId::RealPlkSrX2).sha256,
            "d7abb65092f3808d3aa255ffdab42b1d672883915d90adbdd321204168b9f293"
        );
        assert_eq!(
            model_spec(ModelId::RealPlkSrX4).sha256,
            "8ce692652494e2e5c31e1f7c7ab61eb084e9a450cde727a374f5d6746cfe054b"
        );
        assert_eq!(
            model_spec(ModelId::BsrGanX2).sha256,
            "a76b49585787643b40248e90ffe21ff5d03600b264a062fe54e8ab55e4541183"
        );
        assert_eq!(
            model_spec(ModelId::BsrGanX4).sha256,
            "4ab86cc96d08cdcd9322e8cb825e8c2947947dc840e62d31dcc0d7f099dac364"
        );
        assert_eq!(
            model_spec(ModelId::Okeinla).sha256,
            "76077c2312cae19eb87aa7f5c6879d29324f556d4ba06ed36c50c1f021cc9c7c"
        );
        assert_eq!(
            model_spec(ModelId::RealPlkSrX2).coreml_format,
            CoreMlFormat::MlProgram
        );
        assert_eq!(
            model_spec(ModelId::RealPlkSrX4).coreml_format,
            CoreMlFormat::MlProgram
        );
        assert_eq!(
            model_spec(ModelId::Okeinla).coreml_format,
            CoreMlFormat::MlProgram
        );
        assert_eq!(
            model_spec(ModelId::BsrGanX2).coreml_format,
            CoreMlFormat::Default
        );
        assert_eq!(
            model_spec(ModelId::BsrGanX4).coreml_format,
            CoreMlFormat::Default
        );
        assert_eq!(UpscaleModel::BsrGanX4.tile(), 256);
        assert_eq!(UpscaleModel::BsrGanX4.scale(), 4);
    }

    #[test]
    fn tampered_model_is_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let store = ModelStore::new(dir.path().to_path_buf());
        let path = store.model_path(ModelId::RealPlkSrX2);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, b"not the model").unwrap();
        assert!(matches!(
            store.verify(ModelId::RealPlkSrX2),
            Err(ModelError::HashMismatch { .. })
        ));
    }

    #[test]
    fn missing_model_reports_missing() {
        let dir = tempfile::tempdir().unwrap();
        let store = ModelStore::new(dir.path().to_path_buf());
        assert!(matches!(
            store.verify(ModelId::Okeinla),
            Err(ModelError::Missing { .. })
        ));
        let statuses = store.verify_scope(VerifyScope::Workflow(WorkflowScope::Prepare));
        assert_eq!(statuses.len(), 1);
        assert_eq!(statuses[0].id, ModelId::Okeinla);
        assert_eq!(statuses[0].state, ModelState::Missing);
    }

    #[test]
    #[ignore = "requires BIRDPROC_TEST_MODEL_DIR with imported models"]
    fn real_model_smoke_test() {
        let root = std::env::var_os("BIRDPROC_TEST_MODEL_DIR").unwrap();
        let store = ModelStore::new(root.into());
        for status in store.verify_all() {
            assert_eq!(status.state, ModelState::Installed, "{status:?}");
        }
        let mut cpu_session = store
            .session(UpscaleModel::RealPlkSrX2, ExecutionProvider::Cpu)
            .unwrap();
        assert_eq!(cpu_session.execution_provider(), ExecutionProvider::Cpu);
        let tile = UpscaleModel::RealPlkSrX2.tile();
        let input = vec![0.25f32; (tile * tile * 3) as usize];
        let out = cpu_session.upscale_tile(&input, tile).unwrap();
        assert_eq!(out.len(), (tile * 2 * tile * 2 * 3) as usize);
        assert!(out.iter().all(|v| v.is_finite()));

        let auto_session = store
            .session(UpscaleModel::RealPlkSrX2, ExecutionProvider::Auto)
            .unwrap();
        assert!(matches!(
            auto_session.execution_provider(),
            ExecutionProvider::CoreMl | ExecutionProvider::Cpu
        ));
    }
}
