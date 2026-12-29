//! Unit and fixture-gated tests for the `okeinla` (`bayer_v1`) quad tile adapter.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use bird_core::{CancelToken, ImageDims, ModelId};
use bird_models::{
    BAYER_ORIENTATION, CoreMlFormat, EDGE_PAD, ExecutionProvider, INPUT_KIND, ModelError,
    ModelStore, OUTPUT_SCALE, RAW_INPUT_CHANNELS, RAW_OUTPUT_CHANNELS, RAW_QUAD_TILE,
    RAW_SENSOR_TILE, RawDenoiseSession, RawTileEngine, WB_NORM, model_spec, run_frame_with_engine,
};
use bird_raw::{BayerFrame, CfaPattern, RawMetadata};

struct ConstRawEngine {
    calls: usize,
    rgb: [f32; 3],
}

impl RawTileEngine for ConstRawEngine {
    fn run_quad_tile(&mut self, input_nchw: &[f32]) -> Result<Vec<f32>, ModelError> {
        self.calls += 1;
        let qt = RAW_QUAD_TILE as usize;
        assert_eq!(input_nchw.len(), RAW_INPUT_CHANNELS * qt * qt);

        let st = RAW_SENSOR_TILE as usize;
        let s_hw = st * st;
        let mut out = vec![0.0f32; RAW_OUTPUT_CHANNELS * s_hw];
        for i in 0..s_hw {
            out[i] = self.rgb[0];
            out[s_hw + i] = self.rgb[1];
            out[2 * s_hw + i] = self.rgb[2];
        }
        Ok(out)
    }
}

fn synthetic_rggb(width: u32, height: u32, fill: u16) -> BayerFrame {
    let dims = ImageDims::new(width, height).unwrap();
    let samples = vec![fill; (width * height) as usize];
    BayerFrame {
        dims,
        cfa: CfaPattern::Rggb,
        samples,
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
fn okeinla_contract_constants_match_verified_model() {
    assert_eq!(RAW_QUAD_TILE, 512);
    assert_eq!(RAW_SENSOR_TILE, 1024);
    assert_eq!(RAW_INPUT_CHANNELS, 4);
    assert_eq!(RAW_OUTPUT_CHANNELS, 3);
    assert_eq!(INPUT_KIND, "bayer_v1");
    assert_eq!(BAYER_ORIENTATION, "force_rggb");
    assert_eq!(EDGE_PAD, "mirror_cropped");
    assert_eq!(WB_NORM, "none");
    assert_eq!(OUTPUT_SCALE, "match_gain");
    assert_eq!(
        model_spec(ModelId::Okeinla).coreml_format,
        CoreMlFormat::MlProgram
    );
}

#[test]
fn tiles_1200x800_rggb_frame_and_reports_progress() {
    let frame = synthetic_rggb(1200, 800, 8000);
    let mut engine = ConstRawEngine {
        calls: 0,
        rgb: [0.25, 0.5, 0.75],
    };
    let cancel = CancelToken::new();
    let mut events = Vec::new();
    let (img, _warnings) =
        run_frame_with_engine(&mut engine, &frame, 64, &cancel, &mut |done, total| {
            events.push((done, total));
        })
        .unwrap();

    assert_eq!(img.dims, frame.dims);
    assert_eq!(engine.calls, 2); // 600x400 quads with 512 tile and 32 overlap -> 2x1
    assert_eq!(events, vec![(1, 2), (2, 2)]);
    assert!(img.data.iter().all(|v| v.is_finite()));
}

#[test]
fn pads_small_300x200_frame_with_mirror_cropped_in_quad_space() {
    let frame = synthetic_rggb(300, 200, 4000);
    let mut engine = ConstRawEngine {
        calls: 0,
        rgb: [0.25, 0.5, 0.75],
    };
    let cancel = CancelToken::new();
    let (img, _warnings) =
        run_frame_with_engine(&mut engine, &frame, 64, &cancel, &mut |_, _| {}).unwrap();

    assert_eq!(img.dims, frame.dims);
    assert_eq!(engine.calls, 1);
    assert!(img.data.iter().all(|v| v.is_finite()));
}

#[test]
fn dark_all_zero_tile_does_not_produce_nan_or_inf() {
    let frame = synthetic_rggb(300, 200, 0);
    let mut engine = ConstRawEngine {
        calls: 0,
        rgb: [0.25, 0.5, 0.75],
    };
    let cancel = CancelToken::new();
    let (img, _warnings) =
        run_frame_with_engine(&mut engine, &frame, 64, &cancel, &mut |_, _| {}).unwrap();

    assert_eq!(img.dims, frame.dims);
    assert!(img.data.iter().all(|v| v.is_finite()));
}

#[test]
fn cancelled_token_returns_cancelled_before_first_tile() {
    let frame = synthetic_rggb(300, 200, 4000);
    let mut engine = ConstRawEngine {
        calls: 0,
        rgb: [0.25, 0.5, 0.75],
    };
    let cancel = CancelToken::new();
    cancel.cancel();
    let err = run_frame_with_engine(&mut engine, &frame, 64, &cancel, &mut |_, _| {}).unwrap_err();
    assert!(matches!(err, ModelError::Cancelled));
    assert_eq!(engine.calls, 0);
}

#[test]
fn load_rejects_non_okeinla_models() {
    let dir = tempfile::tempdir().unwrap();
    let store = ModelStore::new(dir.path().to_path_buf());
    let err =
        RawDenoiseSession::load(&store, ModelId::RealPlkSrX2, ExecutionProvider::Cpu).unwrap_err();
    assert!(matches!(err, ModelError::InvalidInput(_)));
}
