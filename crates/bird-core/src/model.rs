//! Model identifiers, modes, and pinned tile/scale geometry.

use serde::{Deserialize, Serialize};

/// Processing mode for the finish workflow.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    /// Non-generative detail-preserving upscaling (`RealPLKSR`).
    Faithful,
    /// Generative restoration upscaling (`BSRGAN`); requires opt-in.
    Rescue,
}

/// Logical identifier for every pinned ONNX model in the Birdproc manifest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ModelId {
    /// `realplksr_x2.onnx` (512px tile, 2× scale, non-generative).
    #[serde(rename = "realplksr_x2")]
    RealPlkSrX2,
    /// `realplksr_x4.onnx` (256px tile, 4× scale, non-generative).
    #[serde(rename = "realplksr_x4")]
    RealPlkSrX4,
    /// `bsrgan_x2.onnx` (512px tile, 2× scale, generative).
    #[serde(rename = "bsrgan_x2")]
    BsrGanX2,
    /// `bsrgan_x4.onnx` (256px tile, 4× scale, generative).
    #[serde(rename = "bsrgan_x4")]
    BsrGanX4,
    /// `okeinla.onnx` (Bayer raw denoiser).
    #[serde(rename = "okeinla")]
    Okeinla,
}

/// Upscaling model selectable in a finish recipe.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum UpscaleModel {
    /// `RealPLKSR` 2× (512px tile, scale 2, non-generative).
    #[serde(rename = "realplksr_x2")]
    RealPlkSrX2,
    /// BSRGAN 2× (512px tile, scale 2, generative).
    #[serde(rename = "bsrgan_x2")]
    BsrGanX2,
    /// `RealPLKSR` 4× (256px tile, scale 4, non-generative).
    #[serde(rename = "realplksr_x4")]
    RealPlkSrX4,
    /// BSRGAN 4× (256px tile, scale 4, generative).
    #[serde(rename = "bsrgan_x4")]
    BsrGanX4,
}

impl UpscaleModel {
    /// Pinned square input tile edge length in pixels.
    #[must_use]
    pub const fn tile(self) -> u32 {
        match self {
            Self::RealPlkSrX2 | Self::BsrGanX2 => 512,
            Self::RealPlkSrX4 | Self::BsrGanX4 => 256,
        }
    }

    /// Integer upscaling factor.
    #[must_use]
    pub const fn scale(self) -> u32 {
        match self {
            Self::RealPlkSrX2 | Self::BsrGanX2 => 2,
            Self::RealPlkSrX4 | Self::BsrGanX4 => 4,
        }
    }

    /// Whether this model is generative (requires `allow_generative`).
    #[must_use]
    pub const fn is_generative(self) -> bool {
        matches!(self, Self::BsrGanX2 | Self::BsrGanX4)
    }

    /// Corresponding [`ModelId`] in the manifest.
    #[must_use]
    pub const fn model_id(self) -> ModelId {
        match self {
            Self::RealPlkSrX2 => ModelId::RealPlkSrX2,
            Self::BsrGanX2 => ModelId::BsrGanX2,
            Self::RealPlkSrX4 => ModelId::RealPlkSrX4,
            Self::BsrGanX4 => ModelId::BsrGanX4,
        }
    }
}
