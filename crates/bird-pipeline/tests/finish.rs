//! Integration tests for crop, detail, clamping, mask blending, and cancellation in `finish_image`.

#![allow(
    clippy::cast_possible_truncation,
    clippy::chunks_exact_to_as_chunks,
    clippy::expect_used,
    clippy::many_single_char_names,
    clippy::missing_const_for_fn,
    clippy::unwrap_used
)]

use std::collections::BTreeSet;

use bird_core::{
    CancelToken, CropRect, FinishConfig, ImageDims, MaskConfig, RunPolicy, validate_finish,
};
use bird_io::{GrayMask, Rgb16Image};
use bird_pipeline::{PipelineError, PipelineStage, TileUpscaler, finish_image};

struct NearestUpscaler {
    tile: u32,
    scale: u32,
}

impl TileUpscaler for NearestUpscaler {
    fn tile(&self) -> u32 {
        self.tile
    }

    fn scale(&self) -> u32 {
        self.scale
    }

    fn run_tile(&mut self, padded_rgb: &[f32]) -> Result<Vec<f32>, PipelineError> {
        let t = self.tile as usize;
        let s = self.scale as usize;
        let out_t = t * s;
        let mut out = vec![0.0f32; out_t * out_t * 3];
        for y in 0..t {
            for x in 0..t {
                let src = (y * t + x) * 3;
                let p = [padded_rgb[src], padded_rgb[src + 1], padded_rgb[src + 2]];
                for dy in 0..s {
                    for dx in 0..s {
                        let dst = ((y * s + dy) * out_t + (x * s + dx)) * 3;
                        out[dst..dst + 3].copy_from_slice(&p);
                    }
                }
            }
        }
        Ok(out)
    }
}

struct OutOfRangeUpscaler {
    tile: u32,
    scale: u32,
}

impl TileUpscaler for OutOfRangeUpscaler {
    fn tile(&self) -> u32 {
        self.tile
    }

    fn scale(&self) -> u32 {
        self.scale
    }

    fn run_tile(&mut self, _padded_rgb: &[f32]) -> Result<Vec<f32>, PipelineError> {
        let out_t = (self.tile * self.scale) as usize;
        let mut out = vec![0.0f32; out_t * out_t * 3];
        for (i, px) in out.chunks_exact_mut(3).enumerate() {
            let v = if i % 2 == 0 { -0.5 } else { 1.5 };
            px[0] = v;
            px[1] = v;
            px[2] = v;
        }
        Ok(out)
    }
}

struct CancellingUpscaler {
    inner: NearestUpscaler,
    cancel: CancelToken,
}

impl TileUpscaler for CancellingUpscaler {
    fn tile(&self) -> u32 {
        self.inner.tile()
    }

    fn scale(&self) -> u32 {
        self.inner.scale()
    }

    fn run_tile(&mut self, padded_rgb: &[f32]) -> Result<Vec<f32>, PipelineError> {
        let out = self.inner.run_tile(padded_rgb)?;
        self.cancel.cancel();
        Ok(out)
    }
}

fn pattern_image(dims: ImageDims) -> Rgb16Image {
    let w = dims.width() as usize;
    let h = dims.height() as usize;
    let mut pixels = Vec::with_capacity(w * h * 3);
    for y in 0..h {
        for x in 0..w {
            let r = ((x * 997 + y * 313) % 65536) as u16;
            let g = ((x * 571 + y * 829) % 65536) as u16;
            let b = ((x * 193 + y * 617) % 65536) as u16;
            pixels.extend_from_slice(&[r, g, b]);
        }
    }
    Rgb16Image { dims, pixels }
}

fn checkerboard_image(dims: ImageDims) -> Rgb16Image {
    let w = dims.width() as usize;
    let h = dims.height() as usize;
    let mut pixels = Vec::with_capacity(w * h * 3);
    for y in 0..h {
        for x in 0..w {
            let v = if (x + y) % 2 == 0 {
                10_000u16
            } else {
                55_000u16
            };
            pixels.extend_from_slice(&[v, v, v]);
        }
    }
    Rgb16Image { dims, pixels }
}

fn test_mask_cfg(strength: u8, feather_centipx: u32) -> MaskConfig {
    MaskConfig {
        strength,
        feather_centipx,
    }
}

#[test]
fn crop_before_upscale_matches_direct_crop() {
    let dims = ImageDims::new(64, 48).unwrap();
    let full = pattern_image(dims);
    let crop = CropRect {
        x: 10,
        y: 5,
        width: 20,
        height: 10,
    };

    let mut cfg = FinishConfig::faithful();
    cfg.crop = Some(crop);
    cfg.detail.amount = 0;
    cfg.overlap = 8;
    let plan = validate_finish(&cfg, RunPolicy::default(), dims).unwrap();

    let out = finish_image(
        full.clone(),
        &plan,
        None,
        Box::new(NearestUpscaler { tile: 64, scale: 2 }),
        &CancelToken::new(),
        &mut |_| {},
    )
    .unwrap();
    assert_eq!(out.dims, ImageDims::new(40, 20).unwrap());

    let direct_dims = ImageDims::new(20, 10).unwrap();
    let mut direct_pixels = Vec::with_capacity(20 * 10 * 3);
    for y in 5..15 {
        for x in 10..30 {
            let i = (y * 64 + x) * 3;
            direct_pixels.extend_from_slice(&full.pixels[i..i + 3]);
        }
    }
    let direct_img = Rgb16Image {
        dims: direct_dims,
        pixels: direct_pixels,
    };
    let mut direct_cfg = FinishConfig::faithful();
    direct_cfg.detail.amount = 0;
    direct_cfg.overlap = 8;
    let direct_plan = validate_finish(&direct_cfg, RunPolicy::default(), direct_dims).unwrap();
    let direct_out = finish_image(
        direct_img,
        &direct_plan,
        None,
        Box::new(NearestUpscaler { tile: 64, scale: 2 }),
        &CancelToken::new(),
        &mut |_| {},
    )
    .unwrap();
    assert_eq!(out.pixels, direct_out.pixels);
}

#[test]
fn detail_amount_zero_leaves_pixels_identical() {
    let dims = ImageDims::new(16, 16).unwrap();
    let img = pattern_image(dims);
    let mut cfg = FinishConfig::faithful();
    cfg.detail.amount = 0;
    cfg.overlap = 8;
    let plan = validate_finish(&cfg, RunPolicy::default(), dims).unwrap();

    let mut stages = Vec::new();
    let out = finish_image(
        img.clone(),
        &plan,
        None,
        Box::new(NearestUpscaler { tile: 64, scale: 2 }),
        &CancelToken::new(),
        &mut |p| stages.push(p.stage),
    )
    .unwrap();
    assert!(!stages.contains(&PipelineStage::Detail));
    assert!(!stages.contains(&PipelineStage::Mask));
    assert!(stages.contains(&PipelineStage::Quantising));

    for y in 0..16 {
        for x in 0..16 {
            let src = (y * 16 + x) * 3;
            let dst = (y * 2 * 32 + x * 2) * 3;
            assert_eq!(&out.pixels[dst..dst + 3], &img.pixels[src..src + 3]);
        }
    }
}

#[test]
fn constant_image_stays_constant_with_detail() {
    let dims = ImageDims::new(16, 16).unwrap();
    let img = Rgb16Image {
        dims,
        pixels: [12_345u16, 30_000, 50_000].repeat(16 * 16),
    };
    let mut cfg = FinishConfig::faithful();
    cfg.detail.amount = 80;
    cfg.detail.radius_centipx = 120;
    cfg.detail.threshold = 0;
    cfg.overlap = 8;
    let plan = validate_finish(&cfg, RunPolicy::default(), dims).unwrap();

    let out = finish_image(
        img,
        &plan,
        None,
        Box::new(NearestUpscaler { tile: 64, scale: 2 }),
        &CancelToken::new(),
        &mut |_| {},
    )
    .unwrap();
    assert!(
        out.pixels
            .chunks_exact(3)
            .all(|p| p == [12_345, 30_000, 50_000])
    );
}

#[test]
fn feather_zero_succeeds_without_nan() {
    let dims = ImageDims::new(16, 16).unwrap();
    let img = checkerboard_image(dims);
    let mask = GrayMask {
        dims,
        data: vec![255u8; 16 * 16],
    };
    let mut cfg = FinishConfig::faithful();
    cfg.detail.amount = 50;
    cfg.detail.threshold = 0;
    cfg.mask = Some(test_mask_cfg(100, 0));
    cfg.overlap = 8;
    let plan = validate_finish(&cfg, RunPolicy::default(), dims).unwrap();

    let out = finish_image(
        img,
        &plan,
        Some(mask),
        Box::new(NearestUpscaler { tile: 64, scale: 2 }),
        &CancelToken::new(),
        &mut |_| {},
    )
    .unwrap();
    assert_eq!(out.dims, ImageDims::new(32, 32).unwrap());
}

#[test]
fn smooth_mask_gradient_produces_more_than_101_levels() {
    let dims = ImageDims::new(256, 8).unwrap();
    let img = checkerboard_image(dims);
    let mut mask_data = Vec::with_capacity(256 * 8);
    for _y in 0..8 {
        for x in 0..=255u8 {
            mask_data.push(x);
        }
    }
    let mask = GrayMask {
        dims,
        data: mask_data,
    };

    let mut cfg = FinishConfig::faithful();
    cfg.detail.amount = 100;
    cfg.detail.radius_centipx = 200;
    cfg.detail.threshold = 0;
    cfg.mask = Some(test_mask_cfg(100, 0));
    cfg.overlap = 8;
    let plan = validate_finish(&cfg, RunPolicy::default(), dims).unwrap();

    let out = finish_image(
        img,
        &plan,
        Some(mask),
        Box::new(NearestUpscaler {
            tile: 256,
            scale: 2,
        }),
        &CancelToken::new(),
        &mut |_| {},
    )
    .unwrap();

    let mut levels = BTreeSet::new();
    let w = out.dims.width() as usize;
    for x in 0..w {
        let idx = (2 * w + x) * 3;
        levels.insert(out.pixels[idx]);
    }
    assert!(
        levels.len() > 101,
        "expected >101 distinct blended levels, got {}",
        levels.len()
    );
}

#[test]
fn mask_strength_zero_and_extremes_and_mismatch() {
    let dims = ImageDims::new(16, 16).unwrap();
    let img = checkerboard_image(dims);

    let bad_mask = GrayMask {
        dims: ImageDims::new(8, 8).unwrap(),
        data: vec![255; 64],
    };
    let mut cfg = FinishConfig::faithful();
    cfg.overlap = 8;
    let plan = validate_finish(&cfg, RunPolicy::default(), dims).unwrap();
    assert!(matches!(
        finish_image(
            img.clone(),
            &plan,
            Some(bad_mask),
            Box::new(NearestUpscaler { tile: 64, scale: 2 }),
            &CancelToken::new(),
            &mut |_| {},
        ),
        Err(PipelineError::InvalidMask(_))
    ));

    let mut base_cfg = FinishConfig::faithful();
    base_cfg.detail.amount = 0;
    base_cfg.overlap = 8;
    let base_plan = validate_finish(&base_cfg, RunPolicy::default(), dims).unwrap();
    let base = finish_image(
        img.clone(),
        &base_plan,
        None,
        Box::new(NearestUpscaler { tile: 64, scale: 2 }),
        &CancelToken::new(),
        &mut |_| {},
    )
    .unwrap();

    let full_mask = GrayMask {
        dims,
        data: vec![255; 16 * 16],
    };
    let mut s0_cfg = FinishConfig::faithful();
    s0_cfg.detail.amount = 80;
    s0_cfg.detail.threshold = 0;
    s0_cfg.mask = Some(test_mask_cfg(0, 0));
    s0_cfg.overlap = 8;
    let s0_plan = validate_finish(&s0_cfg, RunPolicy::default(), dims).unwrap();
    let s0 = finish_image(
        img.clone(),
        &s0_plan,
        Some(full_mask),
        Box::new(NearestUpscaler { tile: 64, scale: 2 }),
        &CancelToken::new(),
        &mut |_| {},
    )
    .unwrap();
    assert_eq!(s0.pixels, base.pixels);

    let zero_mask = GrayMask {
        dims,
        data: vec![0; 16 * 16],
    };
    let mut m0_cfg = s0_cfg;
    m0_cfg.mask = Some(test_mask_cfg(100, 0));
    let m0_plan = validate_finish(&m0_cfg, RunPolicy::default(), dims).unwrap();
    let m0 = finish_image(
        img,
        &m0_plan,
        Some(zero_mask),
        Box::new(NearestUpscaler { tile: 64, scale: 2 }),
        &CancelToken::new(),
        &mut |_| {},
    )
    .unwrap();
    assert_eq!(m0.pixels, base.pixels);
}

#[test]
fn finite_out_of_range_values_clamp_without_wrapping() {
    let dims = ImageDims::new(8, 8).unwrap();
    let img = checkerboard_image(dims);
    let mut cfg = FinishConfig::faithful();
    cfg.detail.amount = 0;
    cfg.overlap = 8;
    let plan = validate_finish(&cfg, RunPolicy::default(), dims).unwrap();

    let out = finish_image(
        img,
        &plan,
        None,
        Box::new(OutOfRangeUpscaler { tile: 64, scale: 2 }),
        &CancelToken::new(),
        &mut |_| {},
    )
    .unwrap();
    assert!(out.pixels.iter().all(|&v| v == 0 || v == 65535));
}

#[test]
fn cancelling_before_detail_returns_cancelled() {
    let dims = ImageDims::new(8, 8).unwrap();
    let img = checkerboard_image(dims);
    let mut cfg = FinishConfig::faithful();
    cfg.detail.amount = 50;
    cfg.overlap = 8;
    let plan = validate_finish(&cfg, RunPolicy::default(), dims).unwrap();
    let cancel = CancelToken::new();

    let err = finish_image(
        img,
        &plan,
        None,
        Box::new(CancellingUpscaler {
            inner: NearestUpscaler { tile: 64, scale: 2 },
            cancel: cancel.clone(),
        }),
        &cancel,
        &mut |_| {},
    )
    .unwrap_err();
    assert_eq!(err, PipelineError::Cancelled);
}
