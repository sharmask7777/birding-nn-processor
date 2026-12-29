//! Request, override, progress, outcome, and estimate types for `bird-workflow`.

use std::path::{Path, PathBuf};

use bird_core::{CropRect, Mode, OutputFormat, RunPolicy, TiffCompression, UpscaleModel};
use bird_models::ExecutionProvider;
use serde::{Deserialize, Serialize};

/// Which Birdproc workflow a job or preset belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum JobKind {
    /// RAW CR3 -> AI-denoised linear DNG.
    Prepare,
    /// 16-bit TIFF -> upscaled, detail-enhanced TIFF/JPEG.
    Finish,
}

impl JobKind {
    /// Lowercase workflow identifier used in paths and sidecars.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Prepare => "prepare",
            Self::Finish => "finish",
        }
    }
}

/// Built-in presets bundled with Birdproc.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BuiltinPreset {
    /// Default faithful Finish preset (`realplksr_x2`).
    Faithful,
    /// Opt-in generative Rescue Finish preset (`bsrgan_x2`).
    Rescue,
    /// Default Prepare preset (`okeinla`).
    R7Natural,
}

impl BuiltinPreset {
    /// Returns the canonical preset name.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Faithful => "faithful",
            Self::Rescue => "rescue",
            Self::R7Natural => "r7-natural",
        }
    }
}

/// Reference to either a built-in preset or a user TOML preset by stem name.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PresetRef {
    /// A built-in preset bundled with Birdproc.
    Builtin(BuiltinPreset),
    /// A user preset loaded from `<data-dir>/presets/{finish,prepare}/<name>.toml`.
    User(String),
}

impl PresetRef {
    /// Returns the preset name as a string slice.
    pub const fn as_str(&self) -> &str {
        match self {
            Self::Builtin(b) => b.as_str(),
            Self::User(name) => name.as_str(),
        }
    }
}

/// Optional field overrides applied on top of a Finish preset.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FinishOverrides {
    /// Override processing mode (`faithful` or `rescue`).
    pub mode: Option<Mode>,
    /// Override upscale model.
    pub model: Option<UpscaleModel>,
    /// Override tile overlap in pixels.
    pub overlap: Option<u32>,
    /// Override detail amount (0..=100).
    pub detail_amount: Option<u8>,
    /// Override detail radius in centipixels (`0.80` -> `80`).
    pub detail_radius_centipx: Option<u32>,
    /// Override detail threshold.
    pub detail_threshold: Option<u8>,
    /// Override optional crop rectangle.
    pub crop: Option<CropRect>,
    /// Override mask strength (0..=100).
    pub mask_strength: Option<u8>,
    /// Override mask feather in centipixels (`8.00` -> `800`).
    pub mask_feather: Option<u32>,
    /// Override output image format.
    pub format: Option<OutputFormat>,
    /// Override TIFF compression.
    pub compression: Option<TiffCompression>,
    /// Override JPEG quality (1..=100).
    pub jpeg_quality: Option<u8>,
}

/// Optional field overrides applied on top of a Prepare preset.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PrepareOverrides {
    /// Override tile overlap in pixels.
    pub overlap: Option<u32>,
    /// Override orientation preservation flag.
    pub keep_orientation: Option<bool>,
}

/// A single Finish job request.
#[derive(Debug, Clone)]
pub struct FinishRequest {
    /// Input 16-bit TIFF path.
    pub input: PathBuf,
    /// Explicit output file path (mutually exclusive with deriving via `output_dir`).
    pub output: Option<PathBuf>,
    /// Output directory used when `output` is `None`.
    pub output_dir: Option<PathBuf>,
    /// Optional preset reference (built-in or user preset name).
    pub preset_ref: Option<PresetRef>,
    /// Optional explicit preset TOML file path (takes precedence over `preset_ref`).
    pub preset_file: Option<PathBuf>,
    /// Field-level overrides applied last.
    pub overrides: FinishOverrides,
    /// Optional subject mask TIFF path.
    pub mask: Option<PathBuf>,
    /// Safety and overwrite policy flags.
    pub policy: RunPolicy,
    /// Requested ONNX Runtime execution provider.
    pub execution_provider: ExecutionProvider,
    /// Optional explicit model store directory.
    pub model_dir: Option<PathBuf>,
}

/// A single Prepare job request.
#[derive(Debug, Clone)]
pub struct PrepareRequest {
    /// Input Canon `.CR3` RAW file path.
    pub input: PathBuf,
    /// Output directory for the derived `.linear.dng`.
    pub output_dir: PathBuf,
    /// Optional preset reference (built-in or user preset name).
    pub preset_ref: Option<PresetRef>,
    /// Optional explicit preset TOML file path (takes precedence over `preset_ref`).
    pub preset_file: Option<PathBuf>,
    /// Field-level overrides applied last.
    pub overrides: PrepareOverrides,
    /// Safety and overwrite policy flags.
    pub policy: RunPolicy,
    /// Requested ONNX Runtime execution provider.
    pub execution_provider: ExecutionProvider,
    /// Optional explicit model store directory.
    pub model_dir: Option<PathBuf>,
}

/// A unified workflow job request executed by [`crate::run_job`].
#[derive(Debug, Clone)]
pub enum JobRequest {
    /// Run the Finish workflow.
    Finish(FinishRequest),
    /// Run the Prepare workflow.
    Prepare(PrepareRequest),
}

impl JobRequest {
    /// Returns the [`JobKind`] for this request.
    pub const fn kind(&self) -> JobKind {
        match self {
            Self::Finish(_) => JobKind::Finish,
            Self::Prepare(_) => JobKind::Prepare,
        }
    }
}

/// Pipeline execution stage reported in [`JobProgress`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Stage {
    /// Reading input image bytes and metadata.
    Reading,
    /// Validating config, dimensions, and output paths.
    Validating,
    /// Loading and verifying the ONNX model session.
    Model,
    /// Running tiled super-resolution inference.
    Upscaling,
    /// Applying frequency/detail enhancement.
    Detail,
    /// Applying subject mask blending.
    Mask,
    /// Quantising float/linear pixels to output bit depth.
    Quantising,
    /// Writing output image and sidecar atomically.
    Writing,
    /// Decoding RAW CR3 sensor data.
    Decoding,
    /// Running tiled RAW denoising inference.
    Denoising,
    /// Encoding linear DNG output.
    Encoding,
}

impl Stage {
    /// Short lowercase label for UI display and CLI logs.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Reading => "reading",
            Self::Validating => "validating",
            Self::Model => "model",
            Self::Upscaling => "upscaling",
            Self::Detail => "detail",
            Self::Mask => "mask",
            Self::Quantising => "quantising",
            Self::Writing => "writing",
            Self::Decoding => "decoding",
            Self::Denoising => "denoising",
            Self::Encoding => "encoding",
        }
    }
}

/// Monotonic progress update emitted during [`crate::run_job`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JobProgress {
    /// Workflow kind.
    pub job: JobKind,
    /// Current stage.
    pub stage: Stage,
    /// Completed work units (`done <= total`).
    pub done: u32,
    /// Total work units (`0` when total is unknown).
    pub total: u32,
}

/// Outcome of a successfully completed [`crate::run_job`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JobOutcome {
    /// Path to the written output image (`.tif`, `.jpg`, or `.linear.dng`).
    pub output_path: PathBuf,
    /// Path to the written `.birdproc.json` sidecar.
    pub sidecar_path: PathBuf,
    /// Non-fatal warnings collected during execution.
    pub warnings: Vec<String>,
    /// Optional path to a previewable output image (`None` for Prepare `.linear.dng`).
    pub preview_source: Option<PathBuf>,
}

/// Pre-run size and tile estimate derived from header metadata only.
#[derive(Debug, Clone, PartialEq)]
pub struct JobEstimate {
    /// Input image dimensions `[width, height]`.
    pub input_dims: [u32; 2],
    /// Estimated output image dimensions `[width, height]`.
    pub output_dims: [u32; 2],
    /// Estimated output size in megapixels.
    pub output_mp: f64,
    /// Number of inference tiles expected.
    pub tile_count: usize,
    /// Estimated output file size in bytes.
    pub estimated_output_bytes: u64,
}

/// Derives the canonical Finish output path in `output_dir`:
/// `<stem>.birdproc-<model_suffix>.<ext>` (`.tif` for TIFF16, `.jpg` for JPEG).
pub fn derive_finish_output_path(
    input: &Path,
    output_dir: &Path,
    model: UpscaleModel,
    format: OutputFormat,
) -> PathBuf {
    let stem = input.file_stem().map_or_else(
        || "output".to_string(),
        |s| s.to_string_lossy().into_owned(),
    );
    let model_tag = match model {
        UpscaleModel::RealPlkSrX2 => "realplksr_x2",
        UpscaleModel::RealPlkSrX4 => "realplksr_x4",
        UpscaleModel::BsrGanX2 => "bsrgan_x2",
        UpscaleModel::BsrGanX4 => "bsrgan_x4",
    };
    let ext = match format {
        OutputFormat::Tiff16 => "tif",
        OutputFormat::Jpeg => "jpg",
    };
    output_dir.join(format!("{stem}.birdproc-{model_tag}.{ext}"))
}
