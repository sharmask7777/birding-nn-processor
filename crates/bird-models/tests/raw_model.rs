//! Unit and fixture-gated tests for the `okeinla` (`bayer_v1`) quad tile adapter.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::suboptimal_flops,
    clippy::similar_names
)]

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

struct NegativeScaledRawEngine {
    scale: f32,
}

impl RawTileEngine for NegativeScaledRawEngine {
    fn run_quad_tile(&mut self, input_nchw: &[f32]) -> Result<Vec<f32>, ModelError> {
        let qt = RAW_QUAD_TILE as usize;
        let q_hw = qt * qt;
        let st = RAW_SENSOR_TILE as usize;
        let s_hw = st * st;
        let mut out = vec![0.0f32; RAW_OUTPUT_CHANNELS * s_hw];
        for qy in 0..qt {
            for qx in 0..qt {
                let qi = qy * qt + qx;
                let r = input_nchw[qi] * self.scale;
                let g =
                    f32::midpoint(input_nchw[q_hw + qi], input_nchw[2 * q_hw + qi]) * self.scale;
                let b = input_nchw[3 * q_hw + qi] * self.scale;
                for dy in 0..2 {
                    for dx in 0..2 {
                        let oi = (qy * 2 + dy) * st + (qx * 2 + dx);
                        out[oi] = r;
                        out[s_hw + oi] = g;
                        out[2 * s_hw + oi] = b;
                    }
                }
            }
        }
        Ok(out)
    }
}

fn synthetic_rggb_gradient(width: u32, height: u32) -> BayerFrame {
    let dims = ImageDims::new(width, height).unwrap();
    let mut samples = vec![0u16; (width * height) as usize];
    for y in 0..height as usize {
        for x in 0..width as usize {
            let t = (x as f32 / width as f32) * 0.5 + (y as f32 / height as f32) * 0.3 + 0.05;
            // Distinct R/G/B weights (green-heavy like foliage/bird scenes).
            let plane_gain = match (y & 1, x & 1) {
                (0, 0) => 0.45, // R
                (1, 1) => 0.55, // B
                _ => 0.90,      // G1 / G2
            };
            let v = (512.0 + t * plane_gain * (16383.0 - 512.0)).round() as u16;
            samples[y * width as usize + x] = v;
        }
    }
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

fn pearson_corr(xs: &[f64], ys: &[f64]) -> f64 {
    let n = xs.len() as f64;
    let mx = xs.iter().sum::<f64>() / n;
    let my = ys.iter().sum::<f64>() / n;
    let mut cov = 0.0;
    let mut vx = 0.0;
    let mut vy = 0.0;
    for (&x, &y) in xs.iter().zip(ys.iter()) {
        let dx = x - mx;
        let dy = y - my;
        cov += dx * dy;
        vx += dx * dx;
        vy += dy * dy;
    }
    cov / (vx.sqrt() * vy.sqrt())
}

#[test]
fn negative_scaled_okeinla_output_matches_input_sign_and_ratios() {
    let frame = synthetic_rggb_gradient(1200, 800);
    let mut engine = NegativeScaledRawEngine { scale: -1750.0 };
    let cancel = CancelToken::new();
    let (img, warnings) =
        run_frame_with_engine(&mut engine, &frame, 64, &cancel, &mut |_, _| {}).unwrap();

    assert!(warnings.is_empty(), "unexpected warnings: {warnings:?}");

    let w = frame.dims.width() as usize;
    let h = frame.dims.height() as usize;
    let inv = 1.0 / f64::from(frame.white - frame.black[0]);
    let mut in_rgb = [0.0f64; 3];
    let mut out_rgb = [0.0f64; 3];
    let mut in_luma = Vec::with_capacity((w / 2) * (h / 2));
    let mut out_luma = Vec::with_capacity((w / 2) * (h / 2));

    for qy in 0..(h / 2) {
        for qx in 0..(w / 2) {
            let r_in = f64::from(frame.samples[(qy * 2) * w + qx * 2] - 512) * inv;
            let g1_in = f64::from(frame.samples[(qy * 2) * w + qx * 2 + 1] - 512) * inv;
            let g2_in = f64::from(frame.samples[(qy * 2 + 1) * w + qx * 2] - 512) * inv;
            let b_in = f64::from(frame.samples[(qy * 2 + 1) * w + qx * 2 + 1] - 512) * inv;
            let g_in = f64::midpoint(g1_in, g2_in);

            let base = ((qy * 2) * w + qx * 2) * 3;
            let r_out = f64::from(img.data[base]);
            let g_out = f64::from(img.data[base + 1]);
            let b_out = f64::from(img.data[base + 2]);

            in_rgb[0] += r_in;
            in_rgb[1] += g_in;
            in_rgb[2] += b_in;
            out_rgb[0] += r_out;
            out_rgb[1] += g_out;
            out_rgb[2] += b_out;
            in_luma.push((r_in + g_in + b_in) / 3.0);
            out_luma.push((r_out + g_out + b_out) / 3.0);
        }
    }

    let n = in_luma.len() as f64;
    for c in 0..3 {
        let mi = in_rgb[c] / n;
        let mo = out_rgb[c] / n;
        assert!(
            (mi - mo).abs() < 1e-3,
            "channel {c} mean mismatch: in={mi:.5} out={mo:.5}"
        );
    }
    let corr = pearson_corr(&in_luma, &out_luma);
    assert!(corr > 0.999, "expected positive correlation, got {corr:.5}");
}

#[test]
fn black_output_from_lit_frame_fails_fast() {
    let frame = synthetic_rggb(300, 200, 8000);
    let mut engine = ConstRawEngine {
        calls: 0,
        rgb: [0.0, 0.0, 0.0],
    };
    let cancel = CancelToken::new();
    let err = run_frame_with_engine(&mut engine, &frame, 64, &cancel, &mut |_, _| {}).unwrap_err();
    match err {
        ModelError::InvalidOutput(msg) => assert!(
            msg.contains("black"),
            "expected black-output guard message, got: {msg}"
        ),
        other => panic!("expected InvalidOutput, got: {other:?}"),
    }
}

#[test]
#[ignore = "requires BIRDPROC_TEST_MODEL_DIR with imported okeinla.onnx"]
fn real_okeinla_synthetic_gradient_is_positive_and_correlated() {
    let model_dir = std::env::var("BIRDPROC_TEST_MODEL_DIR").unwrap();
    let store = ModelStore::new(std::path::PathBuf::from(model_dir));
    let mut session =
        RawDenoiseSession::load(&store, ModelId::Okeinla, ExecutionProvider::Auto).unwrap();

    let frame = synthetic_rggb_gradient(600, 400);
    let cancel = CancelToken::new();
    let (img, warnings) = session
        .run_frame(&frame, 64, &cancel, &mut |_, _| {})
        .unwrap();
    assert!(
        warnings.is_empty(),
        "expected no clamping on synthetic gradient: {warnings:?}"
    );

    let w = frame.dims.width() as usize;
    let h = frame.dims.height() as usize;
    let inv = 1.0 / f64::from(frame.white - frame.black[0]);
    let mut in_luma = Vec::with_capacity((w / 2) * (h / 2));
    let mut out_luma = Vec::with_capacity((w / 2) * (h / 2));
    let mut in_sum = [0.0f64; 3];
    let mut out_sum = [0.0f64; 3];

    for qy in 0..(h / 2) {
        for qx in 0..(w / 2) {
            let r_in = f64::from(frame.samples[(qy * 2) * w + qx * 2] - 512) * inv;
            let g1_in = f64::from(frame.samples[(qy * 2) * w + qx * 2 + 1] - 512) * inv;
            let g2_in = f64::from(frame.samples[(qy * 2 + 1) * w + qx * 2] - 512) * inv;
            let b_in = f64::from(frame.samples[(qy * 2 + 1) * w + qx * 2 + 1] - 512) * inv;
            let g_in = f64::midpoint(g1_in, g2_in);

            let base = ((qy * 2) * w + qx * 2) * 3;
            let r_out = f64::from(img.data[base]);
            let g_out = f64::from(img.data[base + 1]);
            let b_out = f64::from(img.data[base + 2]);

            in_sum[0] += r_in;
            in_sum[1] += g_in;
            in_sum[2] += b_in;
            out_sum[0] += r_out;
            out_sum[1] += g_out;
            out_sum[2] += b_out;
            in_luma.push((r_in + g_in + b_in) / 3.0);
            out_luma.push((r_out + g_out + b_out) / 3.0);
        }
    }

    let n = in_luma.len() as f64;
    let in_rg = in_sum[0] / in_sum[1];
    let out_rg = out_sum[0] / out_sum[1];
    let in_bg = in_sum[2] / in_sum[1];
    let out_bg = out_sum[2] / out_sum[1];
    assert!(
        (in_rg - out_rg).abs() < 0.05,
        "R/G ratio drift: in={in_rg:.4} out={out_rg:.4}"
    );
    assert!(
        (in_bg - out_bg).abs() < 0.05,
        "B/G ratio drift: in={in_bg:.4} out={out_bg:.4}"
    );
    let mean_out = (out_sum[0] + out_sum[1] + out_sum[2]) / (3.0 * n);
    assert!(
        mean_out > 0.1,
        "output unexpectedly dark: mean={mean_out:.4}"
    );
    let corr = pearson_corr(&in_luma, &out_luma);
    assert!(corr > 0.90, "expected strong positive corr, got {corr:.4}");
}
