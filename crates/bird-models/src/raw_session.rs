//! `okeinla` (`bayer_v1`) quad-space tiling session adapter.

use bird_core::{
    CancelToken, FloatImage, ImageDims, ModelId, axis_weights, mirror_index, quad_nchw_index,
    quad_to_sensor_index, tile_spans,
};
use bird_raw::{BayerFrame, CfaPattern};
use ort::session::Session;
use ort::value::Tensor;

use crate::error::ModelError;
use crate::raw_contract::{
    RAW_INPUT_CHANNELS, RAW_OUTPUT_CHANNELS, RAW_QUAD_TILE, RAW_SENSOR_TILE, apply_match_gain,
};
use crate::session::{ExecutionProvider, build_coreml_session, build_cpu_session};
use crate::store::ModelStore;

/// Abstract engine for running a single `[1, 4, 512, 512]` RGGB quad tile.
pub trait RawTileEngine {
    /// Run inference on a `[1, 4, 512, 512]` `f32` NCHW tensor, returning
    /// `[1, 3, 1024, 1024]` `f32` NCHW linear RGB.
    ///
    /// # Errors
    ///
    /// Returns [`ModelError`] on runtime failure or invalid shape.
    fn run_quad_tile(&mut self, input_nchw: &[f32]) -> Result<Vec<f32>, ModelError>;
}

/// Loaded ONNX Runtime RAW Bayer denoise/demosaic session.
#[derive(Debug)]
pub struct RawDenoiseSession {
    session: Session,
    model: ModelId,
    actual_ep: ExecutionProvider,
}

impl RawDenoiseSession {
    /// Load a pinned raw-denoise model from `store`.
    ///
    /// In v1, only [`ModelId::Okeinla`] is accepted for Bayer frames.
    ///
    /// # Errors
    ///
    /// Returns [`ModelError`] if the model is unsupported, missing, fails hash
    /// verification, or cannot be opened with the requested execution provider.
    pub fn load(
        store: &ModelStore,
        model: ModelId,
        ep: ExecutionProvider,
    ) -> Result<Self, ModelError> {
        if model != ModelId::Okeinla {
            return Err(ModelError::InvalidInput(format!(
                "unsupported raw denoise model {model:?}; only Okeinla is supported in v1"
            )));
        }

        let verified = store.verify(model)?;
        let cache_dir = store.coreml_cache_dir();

        let (session, actual_ep) = match ep {
            ExecutionProvider::Cpu => (build_cpu_session(&verified.path)?, ExecutionProvider::Cpu),
            ExecutionProvider::CoreMl => {
                let s = build_coreml_session(
                    &verified.path,
                    verified.descriptor.coreml_format,
                    &cache_dir,
                )?;
                (s, ExecutionProvider::CoreMl)
            }
            ExecutionProvider::Auto => {
                match build_coreml_session(
                    &verified.path,
                    verified.descriptor.coreml_format,
                    &cache_dir,
                ) {
                    Ok(s) => (s, ExecutionProvider::CoreMl),
                    Err(_) => (build_cpu_session(&verified.path)?, ExecutionProvider::Cpu),
                }
            }
        };

        if session.inputs().len() != 1 || session.outputs().len() != 1 {
            return Err(ModelError::InvalidInput(format!(
                "expected 1 input and 1 output, got {} inputs and {} outputs",
                session.inputs().len(),
                session.outputs().len()
            )));
        }

        Ok(Self {
            session,
            model,
            actual_ep,
        })
    }

    /// Actual execution provider active on this session (`CoreMl` or `Cpu`, never `Auto`).
    #[must_use]
    pub const fn execution_provider(&self) -> ExecutionProvider {
        self.actual_ep
    }

    /// Pinned [`ModelId`] bound to this session.
    #[must_use]
    pub const fn model(&self) -> ModelId {
        self.model
    }

    /// Run quad-space tiled Bayer denoising/demosaicing over `frame`.
    ///
    /// Returns `(linear_rgb_image, warnings)`. The output is **not** white-balanced
    /// and matches `frame.dims`.
    ///
    /// # Errors
    ///
    /// Returns [`ModelError`] on invalid frame geometry, cancellation, runtime
    /// failure, or non-finite output.
    pub fn run_frame(
        &mut self,
        frame: &BayerFrame,
        overlap_sensor_px: u32,
        cancel: &CancelToken,
        progress: &mut dyn FnMut(u32, u32),
    ) -> Result<(FloatImage, Vec<String>), ModelError> {
        let mut engine = OrtRawEngine {
            session: &mut self.session,
        };
        run_frame_with_engine(&mut engine, frame, overlap_sensor_px, cancel, progress)
    }
}

struct OrtRawEngine<'a> {
    session: &'a mut Session,
}

impl RawTileEngine for OrtRawEngine<'_> {
    fn run_quad_tile(&mut self, input_nchw: &[f32]) -> Result<Vec<f32>, ModelError> {
        let qt = RAW_QUAD_TILE as usize;
        let expected_in = RAW_INPUT_CHANNELS * qt * qt;
        if input_nchw.len() != expected_in {
            return Err(ModelError::InvalidInput(format!(
                "expected {expected_in} input floats, got {}",
                input_nchw.len()
            )));
        }

        let input_tensor =
            Tensor::from_array(([1usize, RAW_INPUT_CHANNELS, qt, qt], input_nchw.to_vec()))
                .map_err(|e| ModelError::Runtime(e.to_string()))?;

        let outputs = self
            .session
            .run(ort::inputs![input_tensor])
            .map_err(|e| ModelError::Runtime(e.to_string()))?;

        let st = RAW_SENSOR_TILE as usize;
        let expected_out = RAW_OUTPUT_CHANNELS * st * st;
        let (shape, data) = outputs[0]
            .try_extract_tensor::<f32>()
            .map_err(|e| ModelError::InvalidOutput(e.to_string()))?;

        let shape_slice: &[i64] = shape;
        let expected_shape = [
            1i64,
            i64::try_from(RAW_OUTPUT_CHANNELS)
                .map_err(|_| ModelError::InvalidOutput("channel count exceeds i64".to_owned()))?,
            i64::try_from(st)
                .map_err(|_| ModelError::InvalidOutput("output tile exceeds i64".to_owned()))?,
            i64::try_from(st)
                .map_err(|_| ModelError::InvalidOutput("output tile exceeds i64".to_owned()))?,
        ];
        if shape_slice != expected_shape || data.len() != expected_out {
            return Err(ModelError::InvalidOutput(format!(
                "expected output shape {expected_shape:?}, got {shape_slice:?}"
            )));
        }

        Ok(data.to_vec())
    }
}

/// Run quad-space tiled Bayer denoising/demosaicing using any [`RawTileEngine`].
///
/// Exposed for deterministic unit testing without an ONNX Runtime model.
///
/// # Errors
///
/// Returns [`ModelError`] on invalid frame geometry, cancellation, runtime
/// failure, or non-finite output.
#[allow(clippy::too_many_lines, clippy::cast_possible_truncation)]
pub fn run_frame_with_engine<E: RawTileEngine>(
    engine: &mut E,
    frame: &BayerFrame,
    overlap_sensor_px: u32,
    cancel: &CancelToken,
    progress: &mut dyn FnMut(u32, u32),
) -> Result<(FloatImage, Vec<String>), ModelError> {
    if frame.cfa != CfaPattern::Rggb {
        return Err(ModelError::InvalidInput(format!(
            "expected RGGB CFA frame, got {:?}",
            frame.cfa
        )));
    }
    let w = frame.dims.width();
    let h = frame.dims.height();
    if !w.is_multiple_of(2) || !h.is_multiple_of(2) {
        return Err(ModelError::InvalidInput(format!(
            "expected even sensor dimensions, got {w}x{h}"
        )));
    }
    let expected_samples = (w as usize)
        .checked_mul(h as usize)
        .ok_or_else(|| ModelError::InvalidInput("sensor pixel count overflow".to_owned()))?;
    if frame.samples.len() != expected_samples {
        return Err(ModelError::InvalidInput(format!(
            "expected {expected_samples} Bayer samples, got {}",
            frame.samples.len()
        )));
    }

    let mut scales = [0.0f32; 4];
    for c in 0..4 {
        if frame.white <= frame.black[c] {
            return Err(ModelError::InvalidInput(format!(
                "invalid black/white level for plane {c}: black={}, white={}",
                frame.black[c], frame.white
            )));
        }
        scales[c] = 1.0 / f32::from(frame.white - frame.black[c]);
    }

    let qw = w / 2;
    let qh = h / 2;
    let quad_dims = ImageDims::new(qw, qh).map_err(|e| ModelError::InvalidInput(e.to_string()))?;
    let overlap_quads = overlap_sensor_px / 2;
    let spans = tile_spans(quad_dims, RAW_QUAD_TILE, overlap_quads)
        .map_err(|e| ModelError::InvalidInput(e.to_string()))?;
    let total_tiles = u32::try_from(spans.len())
        .map_err(|_| ModelError::InvalidInput("tile count exceeds u32".to_owned()))?;

    let st = RAW_SENSOR_TILE as usize;
    let s_hw = st * st;
    let qt = RAW_QUAD_TILE as usize;
    let expected_out_len = RAW_OUTPUT_CHANNELS * s_hw;

    let out_len = expected_samples
        .checked_mul(3)
        .ok_or_else(|| ModelError::InvalidInput("output buffer size overflow".to_owned()))?;
    let mut accum = vec![0.0f64; out_len];
    let mut weights = vec![0.0f64; expected_samples];
    let mut input_nchw = vec![0.0f32; RAW_INPUT_CHANNELS * qt * qt];
    let mut warnings = Vec::new();
    let mut clamped_count = 0u64;

    let w_usize = w as usize;
    let quad_cols = qw as usize;
    let quad_rows = qh as usize;

    for (idx, span) in spans.iter().enumerate() {
        if cancel.is_cancelled() {
            return Err(ModelError::Cancelled);
        }

        let ox = span.x as usize;
        let oy = span.y as usize;

        // Pack normalized RGGB quads with periodic mirror_cropped reflection in quad space.
        for plane in 0..RAW_INPUT_CHANNELS {
            let black = f32::from(frame.black[plane]);
            let inv_range = scales[plane];
            for ty in 0..qt {
                let qy = mirror_index(oy + ty, quad_rows);
                for tx in 0..qt {
                    let qx = mirror_index(ox + tx, quad_cols);
                    let s_idx = quad_to_sensor_index(qx, qy, plane, w_usize);
                    let raw = f32::from(frame.samples[s_idx]);
                    let norm = (raw - black).max(0.0) * inv_range;
                    let t_idx = quad_nchw_index(plane, ty, tx, qt);
                    input_nchw[t_idx] = norm;
                }
            }
        }

        let mut out_nchw = engine.run_quad_tile(&input_nchw)?;
        if out_nchw.len() != expected_out_len {
            return Err(ModelError::InvalidOutput(format!(
                "expected {expected_out_len} output floats, got {}",
                out_nchw.len()
            )));
        }
        if let Some(pos) = out_nchw.iter().position(|v| !v.is_finite()) {
            return Err(ModelError::InvalidOutput(format!(
                "non-finite output value at index {pos}"
            )));
        }

        let _ = apply_match_gain(&input_nchw, &mut out_nchw, span.width, span.height);

        let sx0 = (span.x * 2) as usize;
        let sy0 = (span.y * 2) as usize;
        let sw = span.width * 2;
        let sh = span.height * 2;
        let wx = axis_weights(sw, overlap_sensor_px)
            .map_err(|e| ModelError::InvalidInput(e.to_string()))?;
        let wy = axis_weights(sh, overlap_sensor_px)
            .map_err(|e| ModelError::InvalidInput(e.to_string()))?;

        for (ly, &wy_raw) in wy.iter().enumerate() {
            let gy = sy0 + ly;
            let wy_val = f64::from(wy_raw);
            let src_row = ly * st;
            for (lx, &wx_raw) in wx.iter().enumerate() {
                let gx = sx0 + lx;
                let weight = f64::from(wx_raw) * wy_val;
                let dst_px = gy * w_usize + gx;
                weights[dst_px] += weight;

                let src_i = src_row + lx;
                let dst_base = dst_px * 3;
                accum[dst_base] = f64::from(out_nchw[src_i]).mul_add(weight, accum[dst_base]);
                accum[dst_base + 1] =
                    f64::from(out_nchw[s_hw + src_i]).mul_add(weight, accum[dst_base + 1]);
                accum[dst_base + 2] =
                    f64::from(out_nchw[2 * s_hw + src_i]).mul_add(weight, accum[dst_base + 2]);
            }
        }

        let done = u32::try_from(idx + 1).unwrap_or(total_tiles);
        progress(done, total_tiles);
    }

    let mut rgb = Vec::with_capacity(out_len);
    for (px, &w_sum) in weights.iter().enumerate() {
        let base = px * 3;
        if w_sum <= 0.0 {
            rgb.push(0.0);
            rgb.push(0.0);
            rgb.push(0.0);
            continue;
        }
        for c in 0..3 {
            let v = (accum[base + c] / w_sum) as f32;
            if !v.is_finite() {
                return Err(ModelError::InvalidOutput(format!(
                    "non-finite blended value at pixel {px} channel {c}"
                )));
            }
            if (0.0..=1.0).contains(&v) {
                rgb.push(v);
            } else {
                clamped_count += 1;
                rgb.push(v.clamp(0.0, 1.0));
            }
        }
    }
    drop(weights);

    if clamped_count > 0 {
        warnings.push(format!(
            "clamped {clamped_count} out-of-range linear RGB values to [0.0, 1.0]"
        ));
    }

    let image = FloatImage {
        dims: frame.dims,
        data: rgb,
    };
    Ok((image, warnings))
}
