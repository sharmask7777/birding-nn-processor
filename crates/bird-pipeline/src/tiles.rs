//! Memory-conscious tiled upscaling with seam blending.

use bird_core::{CancelToken, CoreError, FloatImage, ImageDims, TileSpan, tile_spans, tile_weight};
use bird_io::Rgb16Image;

use crate::PipelineError;

/// Pipeline execution stage reported in progress updates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PipelineStage {
    /// Running tiled model upscaling.
    Upscaling,
    /// Applying local luminance detail enhancement.
    Detail,
    /// Blending enhanced output with a subject mask.
    Mask,
    /// Clamping and quantising floating-point pixels to 16-bit output.
    Quantising,
}

/// Progress snapshot emitted by pipeline stages.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PipelineProgress {
    /// Current pipeline stage.
    pub stage: PipelineStage,
    /// Number of completed work units in this stage.
    pub done: u32,
    /// Total number of work units in this stage.
    pub total: u32,
}

/// Synchronous tile-by-tile image upscaler.
pub trait TileUpscaler {
    /// Expected square input tile side length in pixels.
    fn tile(&self) -> u32;

    /// Integer upscale factor (for example, `2` or `4`).
    fn scale(&self) -> u32;

    /// Upscales one interleaved RGB `f32` tile of shape `tile × tile × 3`.
    ///
    /// # Errors
    ///
    /// Returns [`PipelineError::Model`] if inference fails, or
    /// [`PipelineError::InvalidOutput`] if the model produces invalid data.
    fn run_tile(&mut self, padded_rgb: &[f32]) -> Result<Vec<f32>, PipelineError>;
}

/// Upscales `input` tile-by-tile and blends overlapping regions with ramp weights.
///
/// Only a single `tile × tile × 3` input scratch buffer is allocated for tile
/// conversion; the full input image is never copied to `f32`.
///
/// # Errors
///
/// Returns [`PipelineError::Cancelled`] if `cancel` is triggered before any tile
/// begins, [`PipelineError::InvalidOutput`] if the upscaler returns the wrong
/// buffer length or any non-finite sample in a tile's active output region, or
/// [`PipelineError::Core`] for invalid dimensions, overflow, or allocation failure.
pub fn upscale_tiled(
    input: &Rgb16Image,
    tile: u32,
    scale: u32,
    overlap: u32,
    upscaler: &mut dyn TileUpscaler,
    cancel: &CancelToken,
    progress: &mut dyn FnMut(PipelineProgress),
) -> Result<FloatImage, PipelineError> {
    validate_upscale_args(tile, scale, upscaler)?;

    if cancel.is_cancelled() {
        return Err(PipelineError::Cancelled);
    }

    let in_dims = input.dims;
    let out_w = in_dims
        .width()
        .checked_mul(scale)
        .ok_or(PipelineError::Core(CoreError::ArithmeticOverflow))?;
    let out_h = in_dims
        .height()
        .checked_mul(scale)
        .ok_or(PipelineError::Core(CoreError::ArithmeticOverflow))?;
    let out_dims = ImageDims::new(out_w, out_h)?;

    let spans = tile_spans(in_dims, tile, overlap)?;
    let total = u32::try_from(spans.len())
        .map_err(|_| PipelineError::Core(CoreError::ArithmeticOverflow))?;

    let tile_out = tile
        .checked_mul(scale)
        .ok_or(PipelineError::Core(CoreError::ArithmeticOverflow))?;
    let overlap_out = overlap
        .checked_mul(scale)
        .ok_or(PipelineError::Core(CoreError::ArithmeticOverflow))?;

    let expected_out_len = checked_rgb_len(tile_out, tile_out)?;
    let scratch_len = checked_rgb_len(tile, tile)?;
    let out_pixels = usize::try_from(out_dims.pixel_count())
        .map_err(|_| PipelineError::Core(CoreError::ArithmeticOverflow))?;
    let out_len = out_pixels
        .checked_mul(3)
        .ok_or(PipelineError::Core(CoreError::ArithmeticOverflow))?;

    let mut acc = Vec::new();
    acc.try_reserve_exact(out_len)
        .map_err(|_| PipelineError::Core(CoreError::OutOfMemory))?;
    acc.resize(out_len, 0.0_f32);

    let mut weights = Vec::new();
    weights
        .try_reserve_exact(out_pixels)
        .map_err(|_| PipelineError::Core(CoreError::OutOfMemory))?;
    weights.resize(out_pixels, 0_u32);

    let mut scratch = Vec::new();
    scratch
        .try_reserve_exact(scratch_len)
        .map_err(|_| PipelineError::Core(CoreError::OutOfMemory))?;
    scratch.resize(scratch_len, 0.0_f32);

    let tile_out_usize = usize::try_from(tile_out)
        .map_err(|_| PipelineError::Core(CoreError::ArithmeticOverflow))?;
    let out_w_usize =
        usize::try_from(out_w).map_err(|_| PipelineError::Core(CoreError::ArithmeticOverflow))?;

    for (idx, span) in spans.iter().enumerate() {
        if cancel.is_cancelled() {
            return Err(PipelineError::Cancelled);
        }

        fill_padded_tile(input, span, tile, &mut scratch)?;
        let model_out = upscaler.run_tile(&scratch)?;
        if model_out.len() != expected_out_len {
            return Err(PipelineError::InvalidOutput(format!(
                "expected {expected_out_len} samples for {tile_out}x{tile_out} tile, got {}",
                model_out.len()
            )));
        }

        let out_span = scale_span(span, scale)?;

        accumulate_tile(
            &model_out,
            tile_out_usize,
            &out_span,
            overlap_out,
            out_w_usize,
            &mut acc,
            &mut weights,
        )?;

        let done = u32::try_from(idx + 1)
            .map_err(|_| PipelineError::Core(CoreError::ArithmeticOverflow))?;
        progress(PipelineProgress {
            stage: PipelineStage::Upscaling,
            done,
            total,
        });
    }

    normalize_accumulator(&mut acc, &weights)?;
    drop(weights);
    Ok(FloatImage {
        dims: out_dims,
        data: acc,
    })
}

fn validate_upscale_args(
    tile: u32,
    scale: u32,
    upscaler: &dyn TileUpscaler,
) -> Result<(), PipelineError> {
    if scale == 0 {
        return Err(PipelineError::Core(CoreError::InvalidConfig(
            "upscale factor must be greater than zero".to_owned(),
        )));
    }
    if tile == 0 {
        return Err(PipelineError::Core(CoreError::ZeroDimension));
    }
    if upscaler.tile() != tile {
        return Err(PipelineError::Core(CoreError::InvalidConfig(format!(
            "upscaler tile size {} does not match requested tile size {tile}",
            upscaler.tile()
        ))));
    }
    if upscaler.scale() != scale {
        return Err(PipelineError::Core(CoreError::InvalidConfig(format!(
            "upscaler scale {} does not match requested scale {scale}",
            upscaler.scale()
        ))));
    }
    Ok(())
}

fn scale_span(span: &TileSpan, scale: u32) -> Result<TileSpan, PipelineError> {
    Ok(TileSpan {
        x: span
            .x
            .checked_mul(scale)
            .ok_or(PipelineError::Core(CoreError::ArithmeticOverflow))?,
        y: span
            .y
            .checked_mul(scale)
            .ok_or(PipelineError::Core(CoreError::ArithmeticOverflow))?,
        width: span
            .width
            .checked_mul(scale)
            .ok_or(PipelineError::Core(CoreError::ArithmeticOverflow))?,
        height: span
            .height
            .checked_mul(scale)
            .ok_or(PipelineError::Core(CoreError::ArithmeticOverflow))?,
    })
}

fn normalize_accumulator(acc: &mut [f32], weights: &[u32]) -> Result<(), PipelineError> {
    for (pixel_idx, &w) in weights.iter().enumerate() {
        if w == 0 {
            return Err(PipelineError::Core(CoreError::InvalidConfig(
                "output pixel received zero blend weight".to_owned(),
            )));
        }
        #[allow(clippy::cast_precision_loss)]
        let inv = 1.0_f32 / (w as f32);
        let base = pixel_idx * 3;
        acc[base] *= inv;
        acc[base + 1] *= inv;
        acc[base + 2] *= inv;
    }
    Ok(())
}

fn checked_rgb_len(width: u32, height: u32) -> Result<usize, PipelineError> {
    let w =
        usize::try_from(width).map_err(|_| PipelineError::Core(CoreError::ArithmeticOverflow))?;
    let h =
        usize::try_from(height).map_err(|_| PipelineError::Core(CoreError::ArithmeticOverflow))?;
    w.checked_mul(h)
        .and_then(|p| p.checked_mul(3))
        .ok_or(PipelineError::Core(CoreError::ArithmeticOverflow))
}

fn fill_padded_tile(
    input: &Rgb16Image,
    span: &TileSpan,
    tile: u32,
    scratch: &mut [f32],
) -> Result<(), PipelineError> {
    let in_w = input.dims.width();
    let in_h = input.dims.height();
    let max_x = in_w - 1;
    let max_y = in_h - 1;
    let in_w_usize =
        usize::try_from(in_w).map_err(|_| PipelineError::Core(CoreError::ArithmeticOverflow))?;
    let tile_usize =
        usize::try_from(tile).map_err(|_| PipelineError::Core(CoreError::ArithmeticOverflow))?;

    for dy in 0..tile {
        let src_y = span.y.saturating_add(dy).min(max_y);
        let src_row = usize::try_from(src_y)
            .map_err(|_| PipelineError::Core(CoreError::ArithmeticOverflow))?;
        let tile_row =
            usize::try_from(dy).map_err(|_| PipelineError::Core(CoreError::ArithmeticOverflow))?;

        for dx in 0..tile {
            let src_x = span.x.saturating_add(dx).min(max_x);
            let src_col = usize::try_from(src_x)
                .map_err(|_| PipelineError::Core(CoreError::ArithmeticOverflow))?;
            let tile_col = usize::try_from(dx)
                .map_err(|_| PipelineError::Core(CoreError::ArithmeticOverflow))?;

            let src_idx = (src_row * in_w_usize + src_col) * 3;
            let dst_idx = (tile_row * tile_usize + tile_col) * 3;
            scratch[dst_idx] = f32::from(input.pixels[src_idx]) / 65535.0;
            scratch[dst_idx + 1] = f32::from(input.pixels[src_idx + 1]) / 65535.0;
            scratch[dst_idx + 2] = f32::from(input.pixels[src_idx + 2]) / 65535.0;
        }
    }

    Ok(())
}

fn accumulate_tile(
    model_out: &[f32],
    tile_out_stride: usize,
    out_span: &TileSpan,
    overlap_out: u32,
    out_w: usize,
    acc: &mut [f32],
    weights: &mut [u32],
) -> Result<(), PipelineError> {
    for dy in 0..out_span.height {
        let gy = out_span
            .y
            .checked_add(dy)
            .ok_or(PipelineError::Core(CoreError::ArithmeticOverflow))?;
        let out_row =
            usize::try_from(gy).map_err(|_| PipelineError::Core(CoreError::ArithmeticOverflow))?;
        let tile_row =
            usize::try_from(dy).map_err(|_| PipelineError::Core(CoreError::ArithmeticOverflow))?;

        for dx in 0..out_span.width {
            let gx = out_span
                .x
                .checked_add(dx)
                .ok_or(PipelineError::Core(CoreError::ArithmeticOverflow))?;
            let out_col = usize::try_from(gx)
                .map_err(|_| PipelineError::Core(CoreError::ArithmeticOverflow))?;
            let tile_col = usize::try_from(dx)
                .map_err(|_| PipelineError::Core(CoreError::ArithmeticOverflow))?;

            let src_idx = (tile_row * tile_out_stride + tile_col) * 3;
            let r = model_out[src_idx];
            let g = model_out[src_idx + 1];
            let b = model_out[src_idx + 2];

            if !r.is_finite() || !g.is_finite() || !b.is_finite() {
                return Err(PipelineError::InvalidOutput(format!(
                    "non-finite sample at output ({gx}, {gy})"
                )));
            }

            let w = tile_weight(out_span, overlap_out, gx, gy)?;
            #[allow(clippy::cast_precision_loss)]
            let w_f32 = w as f32;

            let dst_pixel = out_row * out_w + out_col;
            weights[dst_pixel] = weights[dst_pixel]
                .checked_add(w)
                .ok_or(PipelineError::Core(CoreError::ArithmeticOverflow))?;

            let dst_idx = dst_pixel * 3;
            acc[dst_idx] = r.clamp(0.0, 1.0).mul_add(w_f32, acc[dst_idx]);
            acc[dst_idx + 1] = g.clamp(0.0, 1.0).mul_add(w_f32, acc[dst_idx + 1]);
            acc[dst_idx + 2] = b.clamp(0.0, 1.0).mul_add(w_f32, acc[dst_idx + 2]);
        }
    }

    Ok(())
}
