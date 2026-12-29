//! Subject-mask upsampling and Gaussian feathering.

#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    clippy::similar_names,
    clippy::suboptimal_flops
)]

use bird_core::{CoreError, ImageDims};
use bird_io::GrayMask;

use crate::PipelineError;
use crate::detail::gaussian_blur_plane;

/// Upsamples `mask` to `dst_dims` using pixel-center-aligned bilinear interpolation
/// into `[0.0, 1.0]` and optionally applies a separable Gaussian feather blur.
///
/// When `feather_centipx == 0`, the Gaussian blur is short-circuited.
pub(crate) fn prepare_mask_f32(
    mask: &GrayMask,
    dst_dims: ImageDims,
    feather_centipx: u32,
) -> Result<Vec<f32>, PipelineError> {
    let src_w = mask.dims.width() as usize;
    let src_h = mask.dims.height() as usize;
    let dst_w = usize::try_from(dst_dims.width()).map_err(|_| CoreError::ArithmeticOverflow)?;
    let dst_h = usize::try_from(dst_dims.height()).map_err(|_| CoreError::ArithmeticOverflow)?;
    let total = dst_w
        .checked_mul(dst_h)
        .ok_or(CoreError::ArithmeticOverflow)?;

    let mut out = Vec::new();
    out.try_reserve_exact(total)
        .map_err(|_| CoreError::OutOfMemory)?;

    let src_w_f = src_w as f32;
    let src_h_f = src_h as f32;
    let dst_w_f = dst_w as f32;
    let dst_h_f = dst_h as f32;
    let max_x_f = (src_w.saturating_sub(1)) as f32;
    let max_y_f = (src_h.saturating_sub(1)) as f32;

    for dy in 0..dst_h {
        let sy = (((dy as f32 + 0.5) * src_h_f / dst_h_f) - 0.5).clamp(0.0, max_y_f);
        let y0 = sy.floor() as usize;
        let y1 = (y0 + 1).min(src_h.saturating_sub(1));
        let fy = sy - y0 as f32;
        let row0 = y0 * src_w;
        let row1 = y1 * src_w;

        for dx in 0..dst_w {
            let sx = (((dx as f32 + 0.5) * src_w_f / dst_w_f) - 0.5).clamp(0.0, max_x_f);
            let x0 = sx.floor() as usize;
            let x1 = (x0 + 1).min(src_w.saturating_sub(1));
            let fx = sx - x0 as f32;

            let p00 = f32::from(mask.data[row0 + x0]) / 255.0;
            let p10 = f32::from(mask.data[row0 + x1]) / 255.0;
            let p01 = f32::from(mask.data[row1 + x0]) / 255.0;
            let p11 = f32::from(mask.data[row1 + x1]) / 255.0;

            let top = p00 + (p10 - p00) * fx;
            let bot = p01 + (p11 - p01) * fx;
            out.push((top + (bot - top) * fy).clamp(0.0, 1.0));
        }
    }

    if feather_centipx == 0 {
        return Ok(out);
    }

    let sigma = feather_centipx as f32 / 100.0;
    gaussian_blur_plane(&out, dst_dims, sigma)
}
