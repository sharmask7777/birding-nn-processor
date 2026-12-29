//! Integration tests for tiled upscaling with seam blending.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use bird_core::{CancelToken, ImageDims};
use bird_io::Rgb16Image;
use bird_pipeline::{PipelineError, PipelineProgress, PipelineStage, TileUpscaler, upscale_tiled};

struct NearestUpscaler {
    tile: u32,
    scale: u32,
    calls: u32,
}

impl NearestUpscaler {
    const fn new(tile: u32, scale: u32) -> Self {
        Self {
            tile,
            scale,
            calls: 0,
        }
    }
}

impl TileUpscaler for NearestUpscaler {
    fn tile(&self) -> u32 {
        self.tile
    }

    fn scale(&self) -> u32 {
        self.scale
    }

    fn run_tile(&mut self, padded_rgb: &[f32]) -> Result<Vec<f32>, PipelineError> {
        self.calls += 1;
        let t = self.tile as usize;
        let s = self.scale as usize;
        let out_t = t * s;
        let mut out = vec![0.0_f32; out_t * out_t * 3];
        for y in 0..t {
            for x in 0..t {
                let src = (y * t + x) * 3;
                let pixel = [padded_rgb[src], padded_rgb[src + 1], padded_rgb[src + 2]];
                for sy in 0..s {
                    for sx in 0..s {
                        let dst = ((y * s + sy) * out_t + (x * s + sx)) * 3;
                        out[dst] = pixel[0];
                        out[dst + 1] = pixel[1];
                        out[dst + 2] = pixel[2];
                    }
                }
            }
        }
        Ok(out)
    }
}

struct NonFiniteUpscaler {
    tile: u32,
    scale: u32,
    bad_value: f32,
}

impl TileUpscaler for NonFiniteUpscaler {
    fn tile(&self) -> u32 {
        self.tile
    }

    fn scale(&self) -> u32 {
        self.scale
    }

    fn run_tile(&mut self, _padded_rgb: &[f32]) -> Result<Vec<f32>, PipelineError> {
        let out_t = (self.tile * self.scale) as usize;
        let mut out = vec![0.5_f32; out_t * out_t * 3];
        out[0] = self.bad_value;
        Ok(out)
    }
}

struct BiasedNearestUpscaler {
    tile: u32,
    scale: u32,
    call_index: u32,
    bias_step: f32,
}

impl TileUpscaler for BiasedNearestUpscaler {
    fn tile(&self) -> u32 {
        self.tile
    }

    fn scale(&self) -> u32 {
        self.scale
    }

    fn run_tile(&mut self, padded_rgb: &[f32]) -> Result<Vec<f32>, PipelineError> {
        #[allow(clippy::cast_precision_loss)]
        let bias = if self.call_index.is_multiple_of(2) {
            0.0
        } else {
            self.bias_step
        };
        self.call_index += 1;

        let tile = self.tile as usize;
        let scale = self.scale as usize;
        let out_t = tile * scale;
        let mut out = vec![0.0_f32; out_t * out_t * 3];
        for y in 0..tile {
            for x in 0..tile {
                let src = (y * tile + x) * 3;
                let r = (padded_rgb[src] + bias).clamp(0.0, 1.0);
                let g = (padded_rgb[src + 1] + bias).clamp(0.0, 1.0);
                let b = (padded_rgb[src + 2] + bias).clamp(0.0, 1.0);
                for sy in 0..scale {
                    for sx in 0..scale {
                        let dst = ((y * scale + sy) * out_t + (x * scale + sx)) * 3;
                        out[dst] = r;
                        out[dst + 1] = g;
                        out[dst + 2] = b;
                    }
                }
            }
        }
        Ok(out)
    }
}

#[test]
fn constant_image_survives_tiling_exactly() {
    let img = Rgb16Image::filled(ImageDims::new(530, 300).unwrap(), [1234, 50000, 65535]).unwrap();
    for (tile, overlap) in [(64u32, 16u32), (512, 8)] {
        let mut model = NearestUpscaler::new(tile, 2);
        let out = upscale_tiled(
            &img,
            tile,
            2,
            overlap,
            &mut model,
            &CancelToken::new(),
            &mut |_| {},
        )
        .unwrap();
        assert_eq!(out.dims, ImageDims::new(1060, 600).unwrap());
        let expected = [1234.0 / 65535.0, 50000.0 / 65535.0, 1.0];
        assert!(
            out.data
                .as_chunks::<3>()
                .0
                .iter()
                .all(|p| p.iter().zip(expected).all(|(a, b)| (a - b).abs() < 1e-5))
        );
    }
}

#[test]
fn smaller_than_tile_uses_one_tile_and_pads() {
    let img = Rgb16Image::filled(ImageDims::new(30, 20).unwrap(), [10000, 20000, 30000]).unwrap();
    let mut model = NearestUpscaler::new(64, 2);
    let out = upscale_tiled(
        &img,
        64,
        2,
        16,
        &mut model,
        &CancelToken::new(),
        &mut |_| {},
    )
    .unwrap();
    assert_eq!(model.calls, 1);
    assert_eq!(out.dims, ImageDims::new(60, 40).unwrap());
}

#[test]
fn non_finite_model_output_is_rejected() {
    let img = Rgb16Image::filled(ImageDims::new(32, 32).unwrap(), [0, 0, 0]).unwrap();
    for bad_value in [f32::INFINITY, f32::NEG_INFINITY, f32::NAN] {
        let mut model = NonFiniteUpscaler {
            tile: 32,
            scale: 2,
            bad_value,
        };
        let err = upscale_tiled(&img, 32, 2, 4, &mut model, &CancelToken::new(), &mut |_| {})
            .unwrap_err();
        assert!(matches!(err, PipelineError::InvalidOutput(_)));
    }
}

#[test]
fn cancellation_returns_cancelled_before_any_tile() {
    let img = Rgb16Image::filled(ImageDims::new(32, 32).unwrap(), [0, 0, 0]).unwrap();
    let mut model = NearestUpscaler::new(32, 2);
    let cancel = CancelToken::new();
    cancel.cancel();
    let err = upscale_tiled(&img, 32, 2, 4, &mut model, &cancel, &mut |_| {}).unwrap_err();
    assert_eq!(err, PipelineError::Cancelled);
    assert_eq!(model.calls, 0);
}

#[test]
fn seam_blending_smooths_per_tile_bias_on_linear_ramp() {
    let w = 128u32;
    let h = 32u32;
    let dims = ImageDims::new(w, h).unwrap();
    let mut data = Vec::with_capacity((w * h * 3) as usize);
    for _y in 0..h {
        for x in 0..w {
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let v = ((u32::from(x as u16) * 40000) / (w - 1)) as u16;
            data.extend_from_slice(&[v, v, v]);
        }
    }
    let img = Rgb16Image { dims, pixels: data };
    let bias = 0.2_f32;
    let mut model = BiasedNearestUpscaler {
        tile: 64,
        scale: 2,
        call_index: 0,
        bias_step: bias,
    };
    let out = upscale_tiled(
        &img,
        64,
        2,
        16,
        &mut model,
        &CancelToken::new(),
        &mut |_| {},
    )
    .unwrap();

    let out_w = (w * 2) as usize;
    let row = 16usize * out_w;
    let max_step = (0..out_w - 1)
        .map(|x| (out.data[(row + x + 1) * 3] - out.data[(row + x) * 3]).abs())
        .fold(0.0_f32, f32::max);
    // Without blending, the seam would jump by the full bias (0.2).
    assert!(max_step < bias * 0.25, "seam jump too large: {max_step}");
}

#[test]
fn progress_reports_each_tile_and_ends_at_total() {
    let img = Rgb16Image::filled(ImageDims::new(128, 64).unwrap(), [0, 0, 0]).unwrap();
    let mut model = NearestUpscaler::new(64, 2);
    let mut updates: Vec<PipelineProgress> = Vec::new();
    let _out = upscale_tiled(&img, 64, 2, 16, &mut model, &CancelToken::new(), &mut |p| {
        updates.push(p);
    })
    .unwrap();

    assert_eq!(updates.len(), model.calls as usize);
    let last = updates.last().copied().unwrap();
    assert_eq!(last.stage, PipelineStage::Upscaling);
    assert_eq!(last.done, last.total);
    assert_eq!(last.total, model.calls);
    for (idx, p) in updates.iter().enumerate() {
        assert_eq!(p.stage, PipelineStage::Upscaling);
        assert_eq!(p.done as usize, idx + 1);
    }
}
