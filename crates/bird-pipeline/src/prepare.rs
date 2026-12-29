//! Prepare workflow pipeline: EOS R7 CR3 → `okeinla` Bayer denoise/demosaic → linear DNG.

use std::path::Path;
use std::time::Instant;

use bird_core::{
    CancelToken, FloatImage, ImageDims, ModelId, PrepareConfig, RunPolicy, validate_prepare,
};
use bird_dng::{LinearDng, write_linear_dng_atomic};
use bird_io::resolve_output_path;
use bird_models::{ExecutionProvider, ModelStore, RawDenoiseSession};
use bird_raw::{BayerFrame, CfaPattern, RawMetadata, decode_supported_raw};

use crate::PipelineError;

/// Summary report returned by [`prepare_with_backend`] and [`prepare_cr3`].
///
/// Sidecar writing is intentionally performed by the CLI / workflow layer, not here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrepareReport {
    /// Input Bayer sensor dimensions after active-area crop and RGGB alignment.
    pub input_dims: ImageDims,
    /// Output linear RGB DNG dimensions (matches `input_dims`).
    pub output_dims: ImageDims,
    /// Lowercase hex SHA-256 of the input CR3 file.
    pub input_sha256: String,
    /// Lowercase hex SHA-256 of the written linear DNG file.
    pub output_sha256: String,
    /// Raw-denoise model identifier used.
    pub model_id: ModelId,
    /// Actual execution provider used by the denoiser session.
    pub execution_provider: ExecutionProvider,
    /// Non-fatal warnings emitted during processing.
    pub warnings: Vec<String>,
    /// Total wall-clock elapsed time in milliseconds.
    pub elapsed_ms: u64,
}

/// Decodes a supported RAW file into an RGGB-aligned [`BayerFrame`] and its SHA-256 digest.
pub trait FrameDecoder {
    /// Decode `path`, returning `(frame, input_sha256)`.
    ///
    /// # Errors
    ///
    /// Returns [`PipelineError`] if decoding or metadata validation fails.
    fn decode(&mut self, path: &Path) -> Result<(BayerFrame, String), PipelineError>;
}

/// Denoises and demosaics an RGGB [`BayerFrame`] into a linear RGB [`FloatImage`].
pub trait FrameDenoiser {
    /// Return the active [`ExecutionProvider`] for this session.
    fn execution_provider(&self) -> ExecutionProvider;

    /// Denoise `frame` with `overlap` sensor pixels of tile overlap.
    ///
    /// # Errors
    ///
    /// Returns [`PipelineError`] on cancellation or inference failure.
    fn denoise(
        &mut self,
        frame: &BayerFrame,
        overlap: u32,
        cancel: &CancelToken,
        progress: &mut dyn FnMut(u32, u32),
    ) -> Result<(FloatImage, Vec<String>), PipelineError>;
}

/// Encodes a 16-bit interleaved linear RGB buffer into a DNG file.
pub trait DngEncoder {
    /// Atomically write the linear DNG to `path`, returning its SHA-256 digest.
    ///
    /// # Errors
    ///
    /// Returns [`PipelineError`] if layout validation or atomic writing fails.
    fn encode(
        &mut self,
        path: &Path,
        rgb16: &[u16],
        dims: ImageDims,
        metadata: &RawMetadata,
        overwrite: bool,
    ) -> Result<String, PipelineError>;
}

struct RawFileDecoder;

impl FrameDecoder for RawFileDecoder {
    fn decode(&mut self, path: &Path) -> Result<(BayerFrame, String), PipelineError> {
        decode_supported_raw(path).map_err(|err| PipelineError::Io(err.to_string()))
    }
}

struct OrtRawDenoiser {
    session: RawDenoiseSession,
}

impl FrameDenoiser for OrtRawDenoiser {
    fn execution_provider(&self) -> ExecutionProvider {
        self.session.execution_provider()
    }

    fn denoise(
        &mut self,
        frame: &BayerFrame,
        overlap: u32,
        cancel: &CancelToken,
        progress: &mut dyn FnMut(u32, u32),
    ) -> Result<(FloatImage, Vec<String>), PipelineError> {
        self.session
            .run_frame(frame, overlap, cancel, progress)
            .map_err(|err| PipelineError::Model(err.to_string()))
    }
}

struct AtomicDngEncoder {
    software: String,
}

impl DngEncoder for AtomicDngEncoder {
    fn encode(
        &mut self,
        path: &Path,
        rgb16: &[u16],
        dims: ImageDims,
        metadata: &RawMetadata,
        overwrite: bool,
    ) -> Result<String, PipelineError> {
        let dng = LinearDng {
            rgb: rgb16,
            dims,
            metadata,
            software: &self.software,
        };
        write_linear_dng_atomic(path, &dng, overwrite)
            .map_err(|err| PipelineError::Io(err.to_string()))
    }
}

/// Validate that a decoded frame is a full-RAW Canon EOS R7 even-dimensioned RGGB Bayer frame.
fn validate_bayer_frame(frame: &BayerFrame) -> Result<(), PipelineError> {
    if frame.is_c_raw {
        return Err(PipelineError::InvalidOutput(
            "C-RAW is not supported in v1".to_owned(),
        ));
    }
    if frame.metadata.model != "Canon EOS R7" {
        return Err(PipelineError::InvalidOutput(format!(
            "unsupported camera model: {}",
            frame.metadata.model
        )));
    }
    if frame.cfa != CfaPattern::Rggb {
        return Err(PipelineError::InvalidOutput(
            "decoded Bayer frame must be normalized to RGGB".to_owned(),
        ));
    }
    if !frame.dims.width().is_multiple_of(2) || !frame.dims.height().is_multiple_of(2) {
        return Err(PipelineError::InvalidOutput(
            "decoded Bayer frame dimensions must be even".to_owned(),
        ));
    }
    Ok(())
}

/// Validate dimensions and finiteness, then clamp to `[0.0, 1.0]` and quantise to `u16`.
fn quantise_linear_rgb16(
    image: &FloatImage,
    expected: ImageDims,
) -> Result<Vec<u16>, PipelineError> {
    if image.dims != expected {
        return Err(PipelineError::InvalidOutput(format!(
            "denoised output dims {}x{} do not match input {}x{}",
            image.dims.width(),
            image.dims.height(),
            expected.width(),
            expected.height()
        )));
    }
    let expected_len =
        usize::try_from(expected.pixel_count().checked_mul(3).ok_or_else(|| {
            PipelineError::InvalidOutput("output buffer length overflow".to_owned())
        })?)
        .map_err(|_| PipelineError::InvalidOutput("output buffer exceeds usize".to_owned()))?;
    if image.data.len() != expected_len {
        return Err(PipelineError::InvalidOutput(format!(
            "denoised output sample count {} does not match expected {expected_len}",
            image.data.len()
        )));
    }

    let mut rgb16 = Vec::with_capacity(expected_len);
    for &sample in &image.data {
        if !sample.is_finite() {
            return Err(PipelineError::InvalidOutput(
                "denoised output contains non-finite value".to_owned(),
            ));
        }
        let clamped = sample.clamp(0.0, 1.0);
        // Clamp range guarantees [0.0, 65535.5], safe for truncating cast.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let q = clamped.mul_add(65535.0, 0.5).floor() as u16;
        rgb16.push(q);
    }
    Ok(rgb16)
}

/// Run the Prepare workflow using caller-supplied backend traits.
///
/// Order is strictly:
/// 1. Check `cancel`
/// 2. Pre-flight [`resolve_output_path`]
/// 3. Validate [`PrepareConfig`]
/// 4. Decode input RAW
/// 5. Validate EOS R7 / full RAW / even RGGB
/// 6. Denoise/demosaic
/// 7. Drop denoiser to free RAM
/// 8. Validate dims & finiteness, clamp `[0, 1]` and quantise to `u16`
/// 9. Check `cancel`
/// 10. Write linear DNG atomically
/// 11. Return [`PrepareReport`] (without writing any sidecar)
///
/// # Errors
///
/// Returns [`PipelineError`] on validation, cancellation, decode, inference, or encode failure.
#[allow(clippy::too_many_arguments)]
pub fn prepare_with_backend<D, N, E>(
    decoder: &mut D,
    denoiser: N,
    encoder: &mut E,
    input: &Path,
    output_dng: &Path,
    config: &PrepareConfig,
    policy: RunPolicy,
    cancel: &CancelToken,
    progress: &mut dyn FnMut(u32, u32),
) -> Result<PrepareReport, PipelineError>
where
    D: FrameDecoder,
    N: FrameDenoiser,
    E: DngEncoder,
{
    let started = Instant::now();

    if cancel.is_cancelled() {
        return Err(PipelineError::Cancelled);
    }

    let validated = validate_prepare(config, policy)?;
    resolve_output_path(input, output_dng, policy.overwrite)
        .map_err(|err| PipelineError::Io(err.to_string()))?;

    let (frame, input_sha256) = decoder.decode(input)?;
    validate_bayer_frame(&frame)?;

    let mut denoiser = denoiser;
    let execution_provider = denoiser.execution_provider();
    let (linear_rgb, warnings) = denoiser.denoise(&frame, validated.overlap, cancel, progress)?;
    // Drop the denoiser immediately to free ONNX/CoreML session memory before quantise/encode.
    drop(denoiser);

    let rgb16 = quantise_linear_rgb16(&linear_rgb, frame.dims)?;

    if cancel.is_cancelled() {
        return Err(PipelineError::Cancelled);
    }

    let output_sha256 = encoder.encode(
        output_dng,
        &rgb16,
        frame.dims,
        &frame.metadata,
        policy.overwrite,
    )?;

    let elapsed_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);

    Ok(PrepareReport {
        input_dims: frame.dims,
        output_dims: frame.dims,
        input_sha256,
        output_sha256,
        model_id: validated.raw_model,
        execution_provider,
        warnings,
        elapsed_ms,
    })
}

/// Run the production Prepare workflow from a CR3 file to a linear DNG.
///
/// # Errors
///
/// Returns [`PipelineError`] on validation, cancellation, model load, decode, inference, or encode failure.
#[allow(clippy::too_many_arguments)]
pub fn prepare_cr3(
    input: &Path,
    output_dng: &Path,
    config: &PrepareConfig,
    policy: RunPolicy,
    store: &ModelStore,
    ep: ExecutionProvider,
    cancel: &CancelToken,
    progress: &mut dyn FnMut(u32, u32),
) -> Result<PrepareReport, PipelineError> {
    let validated = validate_prepare(config, policy)?;
    let session = RawDenoiseSession::load(store, validated.raw_model, ep)
        .map_err(|err| PipelineError::Model(err.to_string()))?;

    let mut decoder = RawFileDecoder;
    let denoiser = OrtRawDenoiser { session };
    let mut encoder = AtomicDngEncoder {
        software: format!("birdproc {}", env!("CARGO_PKG_VERSION")),
    };

    prepare_with_backend(
        &mut decoder,
        denoiser,
        &mut encoder,
        input,
        output_dng,
        config,
        policy,
        cancel,
        progress,
    )
}
