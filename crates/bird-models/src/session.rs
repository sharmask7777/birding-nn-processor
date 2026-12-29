//! ONNX Runtime session adapter with CoreML/CPU execution-provider fallback.

use std::path::Path;
use std::sync::OnceLock;

use bird_core::UpscaleModel;
use ort::environment::Environment;
use ort::ep::coreml::{CoreML, ModelFormat};
use ort::session::Session;
use ort::value::Tensor;

use crate::error::ModelError;
use crate::manifest::CoreMlFormat;
use crate::store::VerifiedModel;

/// Requested or resolved ONNX Runtime execution provider.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExecutionProvider {
    /// Attempt `CoreML` first; fall back to CPU if registration or session build fails.
    Auto,
    /// Require `CoreML` (fail if unavailable).
    CoreMl,
    /// Use CPU only.
    Cpu,
}

/// Loaded ONNX Runtime upscaling session bound to a single pinned model.
#[derive(Debug)]
pub struct ModelSession {
    session: Session,
    model: UpscaleModel,
    actual_ep: ExecutionProvider,
}

impl ModelSession {
    pub(crate) fn open(
        verified: &VerifiedModel,
        model: UpscaleModel,
        ep: ExecutionProvider,
        coreml_cache_dir: &Path,
    ) -> Result<Self, ModelError> {
        let (session, actual_ep) = match ep {
            ExecutionProvider::Cpu => (build_cpu_session(&verified.path)?, ExecutionProvider::Cpu),
            ExecutionProvider::CoreMl => {
                let s = build_coreml_session(
                    &verified.path,
                    verified.descriptor.coreml_format,
                    coreml_cache_dir,
                )?;
                (s, ExecutionProvider::CoreMl)
            }
            ExecutionProvider::Auto => {
                match build_coreml_session(
                    &verified.path,
                    verified.descriptor.coreml_format,
                    coreml_cache_dir,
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
    pub const fn execution_provider(&self) -> ExecutionProvider {
        self.actual_ep
    }

    /// Pinned [`UpscaleModel`] bound to this session.
    pub const fn model(&self) -> UpscaleModel {
        self.model
    }

    /// Run inference on a single padded `tile × tile` interleaved RGB `[0, 1]` buffer.
    ///
    /// Returns the full **unclamped** `tile*scale × tile*scale` interleaved RGB buffer.
    /// Any `NaN` or `Inf` value in the output is rejected with [`ModelError::InvalidOutput`].
    ///
    /// # Errors
    ///
    /// Returns [`ModelError`] on geometry mismatch, runtime failure, or non-finite output.
    pub fn upscale_tile(&mut self, padded_rgb: &[f32], tile: u32) -> Result<Vec<f32>, ModelError> {
        let expected_tile = self.model.tile();
        if tile != expected_tile {
            return Err(ModelError::InvalidInput(format!(
                "expected tile size {expected_tile}, got {tile}"
            )));
        }
        let tile_usize = tile as usize;
        let hw = tile_usize
            .checked_mul(tile_usize)
            .ok_or_else(|| ModelError::InvalidInput("tile pixel count overflow".to_owned()))?;
        let expected_in_len = hw
            .checked_mul(3)
            .ok_or_else(|| ModelError::InvalidInput("tile input length overflow".to_owned()))?;
        if padded_rgb.len() != expected_in_len {
            return Err(ModelError::InvalidInput(format!(
                "expected {expected_in_len} input floats, got {}",
                padded_rgb.len()
            )));
        }

        // Convert interleaved HWC -> NCHW [1, 3, tile, tile].
        let mut nchw = vec![0.0f32; expected_in_len];
        for i in 0..hw {
            nchw[i] = padded_rgb[i * 3];
            nchw[hw + i] = padded_rgb[i * 3 + 1];
            nchw[2 * hw + i] = padded_rgb[i * 3 + 2];
        }

        let input_tensor = Tensor::from_array(([1usize, 3, tile_usize, tile_usize], nchw))
            .map_err(|e| ModelError::Runtime(e.to_string()))?;

        let outputs = self
            .session
            .run(ort::inputs![input_tensor])
            .map_err(|e| ModelError::Runtime(e.to_string()))?;

        let out_tile = tile_usize
            .checked_mul(self.model.scale() as usize)
            .ok_or_else(|| ModelError::InvalidOutput("output tile overflow".to_owned()))?;
        let out_hw = out_tile
            .checked_mul(out_tile)
            .ok_or_else(|| ModelError::InvalidOutput("output pixel count overflow".to_owned()))?;
        let expected_out_len = out_hw
            .checked_mul(3)
            .ok_or_else(|| ModelError::InvalidOutput("output length overflow".to_owned()))?;

        let (shape, data) = outputs[0]
            .try_extract_tensor::<f32>()
            .map_err(|e| ModelError::InvalidOutput(e.to_string()))?;

        let shape_slice: &[i64] = shape;
        let expected_shape = [
            1i64,
            3i64,
            i64::try_from(out_tile)
                .map_err(|_| ModelError::InvalidOutput("output tile exceeds i64".to_owned()))?,
            i64::try_from(out_tile)
                .map_err(|_| ModelError::InvalidOutput("output tile exceeds i64".to_owned()))?,
        ];
        if shape_slice != expected_shape || data.len() != expected_out_len {
            return Err(ModelError::InvalidOutput(format!(
                "expected output shape {expected_shape:?}, got {shape_slice:?}"
            )));
        }

        // Convert NCHW -> interleaved HWC, rejecting NaN/Inf without clamping.
        let mut hwc = Vec::with_capacity(expected_out_len);
        for i in 0..out_hw {
            let r = data[i];
            let g = data[out_hw + i];
            let b = data[2 * out_hw + i];
            if !r.is_finite() || !g.is_finite() || !b.is_finite() {
                return Err(ModelError::InvalidOutput(format!(
                    "non-finite output value at pixel {i}"
                )));
            }
            hwc.push(r);
            hwc.push(g);
            hwc.push(b);
        }

        Ok(hwc)
    }
}

static SHARED_ENV: OnceLock<Result<Environment, String>> = OnceLock::new();

pub(crate) fn shared_env() -> Result<&'static Environment, ModelError> {
    let result = SHARED_ENV.get_or_init(|| {
        ort::init()
            .with_name("birdproc")
            .build()
            .map_err(|e| e.to_string())
    });
    match result {
        Ok(env) => Ok(env),
        Err(msg) => Err(ModelError::Runtime(msg.clone())),
    }
}

pub(crate) fn build_cpu_session(path: &Path) -> Result<Session, ModelError> {
    let env = shared_env()?;
    Session::builder(env)
        .map_err(|e| ModelError::Runtime(e.to_string()))?
        .commit_from_file(path)
        .map_err(|e| ModelError::Runtime(e.to_string()))
}

pub(crate) fn build_coreml_session(
    path: &Path,
    format: CoreMlFormat,
    cache_dir: &Path,
) -> Result<Session, ModelError> {
    std::fs::create_dir_all(cache_dir)?;

    let env = shared_env()?;

    let mut coreml = CoreML::default().with_model_cache_dir(cache_dir.to_string_lossy());
    if format == CoreMlFormat::MlProgram {
        coreml = coreml.with_model_format(ModelFormat::MLProgram);
    }

    Session::builder(env)
        .map_err(|e| ModelError::Runtime(e.to_string()))?
        .with_execution_providers([coreml.build().error_on_failure()])
        .map_err(|e| ModelError::Runtime(e.to_string()))?
        .commit_from_file(path)
        .map_err(|e| ModelError::Runtime(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_env_returns_same_singleton_pointer() {
        let first = shared_env().expect("first shared_env init should succeed");
        let second = shared_env().expect("second shared_env call should succeed");
        assert!(std::ptr::eq(first, second));
    }
}
