//! Pinned model manifest registry.

use bird_core::{ModelId, UpscaleModel};

/// `CoreML` model serialization format requested for an ONNX model.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CoreMlFormat {
    /// Default `CoreML` `NeuralNetwork` format.
    Default,
    /// `CoreML` `MLProgram` format (preferred for `RealPLKSR` and `Okeinla`).
    MlProgram,
}

/// Static manifest entry describing a single hash-pinned ONNX model.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ModelDescriptor {
    /// Logical model identifier.
    pub id: ModelId,
    /// Relative destination path under the Birdproc model store root.
    pub store_rel_path: &'static str,
    /// Relative source path under the darktable model directory.
    pub darktable_rel_path: &'static str,
    /// Pinned lowercase hex SHA-256 digest.
    pub sha256: &'static str,
    /// `CoreML` compiled model format.
    pub coreml_format: CoreMlFormat,
    /// Optional upscaling geometry reference from `bird-core`.
    pub upscale_model: Option<UpscaleModel>,
}

/// Consolidated registry of all five hash-pinned Birdproc models.
pub const MODEL_REGISTRY: &[ModelDescriptor] = &[
    ModelDescriptor {
        id: ModelId::RealPlkSrX2,
        store_rel_path: "upscale/realplksr_x2.onnx",
        darktable_rel_path: "upscale-realplksr/model_x2.onnx",
        sha256: "d7abb65092f3808d3aa255ffdab42b1d672883915d90adbdd321204168b9f293",
        coreml_format: CoreMlFormat::MlProgram,
        upscale_model: Some(UpscaleModel::RealPlkSrX2),
    },
    ModelDescriptor {
        id: ModelId::RealPlkSrX4,
        store_rel_path: "upscale/realplksr_x4.onnx",
        darktable_rel_path: "upscale-realplksr/model_x4.onnx",
        sha256: "8ce692652494e2e5c31e1f7c7ab61eb084e9a450cde727a374f5d6746cfe054b",
        coreml_format: CoreMlFormat::MlProgram,
        upscale_model: Some(UpscaleModel::RealPlkSrX4),
    },
    ModelDescriptor {
        id: ModelId::BsrGanX2,
        store_rel_path: "upscale/bsrgan_x2.onnx",
        darktable_rel_path: "upscale-bsrgan/model_x2.onnx",
        sha256: "a76b49585787643b40248e90ffe21ff5d03600b264a062fe54e8ab55e4541183",
        coreml_format: CoreMlFormat::Default,
        upscale_model: Some(UpscaleModel::BsrGanX2),
    },
    ModelDescriptor {
        id: ModelId::BsrGanX4,
        store_rel_path: "upscale/bsrgan_x4.onnx",
        darktable_rel_path: "upscale-bsrgan/model_x4.onnx",
        sha256: "4ab86cc96d08cdcd9322e8cb825e8c2947947dc840e62d31dcc0d7f099dac364",
        coreml_format: CoreMlFormat::Default,
        upscale_model: Some(UpscaleModel::BsrGanX4),
    },
    ModelDescriptor {
        id: ModelId::Okeinla,
        store_rel_path: "raw/okeinla.onnx",
        darktable_rel_path: "rawdenoise-okeinla/model_bayer.onnx",
        sha256: "76077c2312cae19eb87aa7f5c6879d29324f556d4ba06ed36c50c1f021cc9c7c",
        coreml_format: CoreMlFormat::MlProgram,
        upscale_model: None,
    },
];

/// Look up the pinned [`ModelDescriptor`] for `id`.
pub fn model_spec(id: ModelId) -> &'static ModelDescriptor {
    for desc in MODEL_REGISTRY {
        if desc.id == id {
            return desc;
        }
    }
    unreachable!("every ModelId variant is present in MODEL_REGISTRY")
}
