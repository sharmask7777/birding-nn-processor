//! Command-line argument definitions using `clap`.

use std::path::PathBuf;

use bird_core::{ModelId, OutputFormat, TiffCompression};
use bird_models::{ExecutionProvider, WorkflowScope};
use clap::{Args, Parser, Subcommand, ValueEnum};

/// Birdproc: verified upscaling and detail enhancement CLI for bird photography.
#[derive(Debug, Parser)]
#[command(name = "birdproc", version, about)]
pub(crate) struct Cli {
    #[command(subcommand)]
    pub(crate) command: Command,
}

#[derive(Debug, Subcommand)]
pub(crate) enum Command {
    /// Manage hash-pinned ONNX models.
    Models(ModelsArgs),
    /// Inspect built-in and user presets.
    Presets(PresetsArgs),
    /// Check local environment, model store, and execution providers.
    Doctor(DoctorArgs),
    /// Upscale and finish exported 16-bit sRGB TIFF images.
    Finish(FinishArgs),
    /// Prepare Canon EOS R7 CR3 RAW files into linear DNGs using `okeinla`.
    Prepare(PrepareArgs),
}

#[derive(Debug, Args)]
pub(crate) struct ModelsArgs {
    #[command(subcommand)]
    pub(crate) command: ModelsCommand,
}

#[derive(Debug, Subcommand)]
pub(crate) enum ModelsCommand {
    /// Import pinned ONNX models from a local directory into the Birdproc store.
    Import {
        /// Source directory containing ONNX model files.
        #[arg(long = "from")]
        from: Option<PathBuf>,
        /// Import only a specific model ID.
        #[arg(long)]
        model: Option<String>,
        /// Override the Birdproc model store directory.
        #[arg(long)]
        model_dir: Option<PathBuf>,
    },
    /// List pinned models and their installation status.
    List {
        /// Override the Birdproc model store directory.
        #[arg(long)]
        model_dir: Option<PathBuf>,
        /// Emit machine-readable JSON on stdout.
        #[arg(long)]
        json: bool,
    },
    /// Verify SHA-256 digests of installed models.
    Verify {
        /// Verify models for a specific workflow.
        #[arg(long, conflicts_with = "model")]
        workflow: Option<WorkflowArg>,
        /// Verify a single model ID.
        #[arg(long, conflicts_with = "workflow")]
        model: Option<String>,
        /// Override the Birdproc model store directory.
        #[arg(long)]
        model_dir: Option<PathBuf>,
    },
}

#[derive(Debug, Args)]
pub(crate) struct PresetsArgs {
    #[command(subcommand)]
    pub(crate) command: PresetsCommand,
}

#[derive(Debug, Subcommand)]
pub(crate) enum PresetsCommand {
    /// List available presets.
    List {
        /// Workflow to list presets for.
        #[arg(long, default_value = "finish")]
        workflow: WorkflowArg,
        /// Emit machine-readable JSON on stdout.
        #[arg(long)]
        json: bool,
    },
    /// Show the resolved configuration of a preset.
    Show {
        /// Preset name.
        name: String,
        /// Workflow the preset belongs to.
        #[arg(long, default_value = "finish")]
        workflow: WorkflowArg,
        /// Emit machine-readable JSON on stdout.
        #[arg(long)]
        json: bool,
    },
}

#[derive(Debug, Args)]
pub(crate) struct DoctorArgs {
    /// Override the Birdproc model store directory.
    #[arg(long)]
    pub(crate) model_dir: Option<PathBuf>,
    /// Emit machine-readable JSON on stdout.
    #[arg(long)]
    pub(crate) json: bool,
}

#[derive(Debug, Args)]
#[allow(clippy::struct_excessive_bools)]
pub(crate) struct FinishArgs {
    /// Input 16-bit sRGB TIFF file(s). Repeatable for batch processing.
    #[arg(long, required = true)]
    pub(crate) input: Vec<PathBuf>,
    /// Output file path (single input only).
    #[arg(long, conflicts_with = "output_dir")]
    pub(crate) output: Option<PathBuf>,
    /// Output directory (required for multi-input batches).
    #[arg(long, conflicts_with = "output")]
    pub(crate) output_dir: Option<PathBuf>,
    /// Built-in or user preset name (default: faithful).
    #[arg(long)]
    pub(crate) preset: Option<String>,
    /// Load complete recipe from a TOML preset file.
    #[arg(long, conflicts_with = "from_sidecar")]
    pub(crate) preset_file: Option<PathBuf>,
    /// Replay sanitized recipe from a previous `.birdproc.json` sidecar.
    #[arg(long, conflicts_with = "preset_file")]
    pub(crate) from_sidecar: Option<PathBuf>,
    /// Override the upscaling model ID.
    #[arg(long)]
    pub(crate) model: Option<String>,
    /// Override tile overlap in pixels.
    #[arg(long)]
    pub(crate) overlap: Option<u32>,
    /// Override detail enhancement amount (0..=100).
    #[arg(long)]
    pub(crate) detail_amount: Option<u8>,
    /// Override detail enhancement radius in decimal pixels (0.20..=2.00).
    #[arg(long)]
    pub(crate) detail_radius: Option<String>,
    /// Override detail enhancement threshold (0..=100).
    #[arg(long)]
    pub(crate) detail_threshold: Option<u8>,
    /// Path to an optional grayscale PNG/TIFF mask.
    #[arg(long)]
    pub(crate) mask: Option<PathBuf>,
    /// Override mask strength (0..=100).
    #[arg(long)]
    pub(crate) mask_strength: Option<u8>,
    /// Override mask feather radius in decimal pixels (0.00..=64.00).
    #[arg(long)]
    pub(crate) mask_feather: Option<String>,
    /// Optional crop rectangle `x,y,w,h` in input pixels.
    #[arg(long)]
    pub(crate) crop: Option<String>,
    /// Override output format.
    #[arg(long)]
    pub(crate) format: Option<FormatArg>,
    /// Override TIFF compression.
    #[arg(long)]
    pub(crate) compression: Option<CompressionArg>,
    /// Override JPEG quality (1..=100).
    #[arg(long)]
    pub(crate) jpeg_quality: Option<u8>,
    /// Explicitly allow generative (rescue) models.
    #[arg(long)]
    pub(crate) allow_generative: bool,
    /// Explicitly allow 4x upscaling.
    #[arg(long)]
    pub(crate) allow_4x: bool,
    /// Allow overwriting existing output files.
    #[arg(long)]
    pub(crate) overwrite: bool,
    /// Skip inputs whose derived output file already exists.
    #[arg(long)]
    pub(crate) skip_existing: bool,
    /// Validate and print planned work without loading a model or writing files.
    #[arg(long)]
    pub(crate) dry_run: bool,
    /// Execution provider selection.
    #[arg(long, default_value = "auto")]
    pub(crate) ep: EpArg,
    /// Override the Birdproc model store directory.
    #[arg(long)]
    pub(crate) model_dir: Option<PathBuf>,
    /// Emit a single JSON object to stdout; progress and warnings go to stderr.
    #[arg(long)]
    pub(crate) json: bool,
}

#[derive(Debug, Args)]
#[allow(clippy::struct_excessive_bools)]
pub(crate) struct PrepareArgs {
    /// Input Canon EOS R7 full-RAW CR3 file(s). Repeatable for batch processing.
    #[arg(long, required = true)]
    pub(crate) input: Vec<PathBuf>,
    /// Output directory where `<stem>.linear.dng` and sidecars are written.
    #[arg(long)]
    pub(crate) output_dir: PathBuf,
    /// Built-in or user Prepare preset name (default: r7-natural).
    #[arg(long)]
    pub(crate) preset: Option<String>,
    /// Load complete Prepare recipe from a TOML preset file.
    #[arg(long, conflicts_with = "from_sidecar")]
    pub(crate) preset_file: Option<PathBuf>,
    /// Replay sanitized Prepare recipe from a previous `.birdproc.json` sidecar.
    #[arg(long, conflicts_with = "preset_file")]
    pub(crate) from_sidecar: Option<PathBuf>,
    /// Override tile overlap in sensor pixels (multiple of 16, 16..=512).
    #[arg(long)]
    pub(crate) overlap: Option<u32>,
    /// Allow overwriting existing output files.
    #[arg(long)]
    pub(crate) overwrite: bool,
    /// Skip inputs whose derived output file already exists.
    #[arg(long)]
    pub(crate) skip_existing: bool,
    /// Validate and print planned work without loading a model or writing files.
    #[arg(long)]
    pub(crate) dry_run: bool,
    /// Override the Birdproc model store directory.
    #[arg(long)]
    pub(crate) model_dir: Option<PathBuf>,
    /// Execution provider selection.
    #[arg(long, default_value = "auto")]
    pub(crate) ep: EpArg,
    /// Emit a single JSON object to stdout; progress and warnings go to stderr.
    #[arg(long)]
    pub(crate) json: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub(crate) enum WorkflowArg {
    Finish,
    Prepare,
}

impl WorkflowArg {
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Finish => "finish",
            Self::Prepare => "prepare",
        }
    }

    pub(crate) const fn scope(self) -> WorkflowScope {
        match self {
            Self::Finish => WorkflowScope::Finish,
            Self::Prepare => WorkflowScope::Prepare,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub(crate) enum EpArg {
    Auto,
    Coreml,
    Cpu,
}

impl From<EpArg> for ExecutionProvider {
    fn from(value: EpArg) -> Self {
        match value {
            EpArg::Auto => Self::Auto,
            EpArg::Coreml => Self::CoreMl,
            EpArg::Cpu => Self::Cpu,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub(crate) enum FormatArg {
    Tiff16,
    Jpeg,
}

impl From<FormatArg> for OutputFormat {
    fn from(value: FormatArg) -> Self {
        match value {
            FormatArg::Tiff16 => Self::Tiff16,
            FormatArg::Jpeg => Self::Jpeg,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub(crate) enum CompressionArg {
    None,
    Deflate,
}

impl From<CompressionArg> for TiffCompression {
    fn from(value: CompressionArg) -> Self {
        match value {
            CompressionArg::None => Self::None,
            CompressionArg::Deflate => Self::Deflate,
        }
    }
}

/// Parses a CLI model ID string into [`ModelId`].
pub(crate) fn parse_model_id(raw: &str) -> Option<ModelId> {
    match raw {
        "realplksr_x2" => Some(ModelId::RealPlkSrX2),
        "realplksr_x4" => Some(ModelId::RealPlkSrX4),
        "bsrgan_x2" => Some(ModelId::BsrGanX2),
        "bsrgan_x4" => Some(ModelId::BsrGanX4),
        "okeinla" => Some(ModelId::Okeinla),
        _ => None,
    }
}

/// Formats a [`ModelId`] as its canonical lowercase CLI string.
pub(crate) const fn model_id_str(id: ModelId) -> &'static str {
    match id {
        ModelId::RealPlkSrX2 => "realplksr_x2",
        ModelId::RealPlkSrX4 => "realplksr_x4",
        ModelId::BsrGanX2 => "bsrgan_x2",
        ModelId::BsrGanX4 => "bsrgan_x4",
        ModelId::Okeinla => "okeinla",
    }
}
