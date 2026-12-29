//! Separable Gaussian blur and luminance detail delta computation.

#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    clippy::suboptimal_flops
)]

use bird_core::{CoreError, ImageDims};

use crate::PipelineError;

/// Builds a normalized 1D Gaussian kernel for the given `sigma`.
///
/// The half-width is `ceil(3.0 * sigma).max(1.0)`.
pub(crate) fn gaussian_kernel_1d(sigma: f32) -> Result<Vec<f32>, PipelineError> {
    let half_width = (3.0 * sigma).ceil().max(1.0) as usize;
    let len = half_width
        .checked_mul(2)
        .and_then(|v| v.checked_add(1))
        .ok_or(CoreError::ArithmeticOverflow)?;
    let mut kernel = Vec::new();
    kernel
        .try_reserve_exact(len)
        .map_err(|_| CoreError::OutOfMemory)?;

    let two_sigma_sq = 2.0 * sigma * sigma;
    let mut sum = 0.0f32;
    for i in 0..len {
        let offset = i as isize - half_width as isize;
        let d = offset as f32;
        let w = (-(d * d) / two_sigma_sq).exp();
        kernel.push(w);
        sum += w;
    }

    if sum > 0.0 && sum.is_finite() {
        for w in &mut kernel {
            *w /= sum;
        }
    }
    Ok(kernel)
}

/// Applies a separable 1D Gaussian blur with clamp-to-edge borders to a single-channel plane.
pub(crate) fn gaussian_blur_plane(
    src: &[f32],
    dims: ImageDims,
    sigma: f32,
) -> Result<Vec<f32>, PipelineError> {
    let width = usize::try_from(dims.width()).map_err(|_| CoreError::ArithmeticOverflow)?;
    let height = usize::try_from(dims.height()).map_err(|_| CoreError::ArithmeticOverflow)?;
    let total = width
        .checked_mul(height)
        .ok_or(CoreError::ArithmeticOverflow)?;
    if src.len() != total {
        return Err(PipelineError::Core(CoreError::InvalidConfig(
            "plane buffer length does not match dimensions".to_owned(),
        )));
    }

    let kernel = gaussian_kernel_1d(sigma)?;
    let half = kernel.len() / 2;

    let mut temp = Vec::new();
    temp.try_reserve_exact(total)
        .map_err(|_| CoreError::OutOfMemory)?;
    temp.resize(total, 0.0f32);

    // Horizontal pass.
    let max_x = width.saturating_sub(1);
    for y in 0..height {
        let row = y * width;
        for x in 0..width {
            let mut acc = 0.0f32;
            for (k, &kw) in kernel.iter().enumerate() {
                let sx = x.saturating_add(k).saturating_sub(half).min(max_x);
                acc += src[row + sx] * kw;
            }
            temp[row + x] = acc;
        }
    }

    let mut dst = Vec::new();
    dst.try_reserve_exact(total)
        .map_err(|_| CoreError::OutOfMemory)?;
    dst.resize(total, 0.0f32);

    // Vertical pass.
    let max_y = height.saturating_sub(1);
    for y in 0..height {
        let row = y * width;
        for x in 0..width {
            let mut acc = 0.0f32;
            for (k, &kw) in kernel.iter().enumerate() {
                let sy = y.saturating_add(k).saturating_sub(half).min(max_y);
                acc += temp[sy * width + x] * kw;
            }
            dst[row + x] = acc;
        }
    }

    Ok(dst)
}

/// Computes the soft-thresholded luminance detail delta for an interleaved RGB `f32` image.
///
/// Uses Rec.709 luminance `Y = 0.2126 R + 0.7152 G + 0.0722 B`, blurs `Y` with a separable
/// Gaussian of `sigma = radius_centipx / 100.0`, and applies soft thresholding with
/// `t = threshold / 255.0`.
pub(crate) fn compute_detail_delta(
    rgb: &[f32],
    dims: ImageDims,
    radius_centipx: u32,
    threshold: u8,
) -> Result<Vec<f32>, PipelineError> {
    let pixel_count =
        usize::try_from(dims.pixel_count()).map_err(|_| CoreError::ArithmeticOverflow)?;
    let expected_rgb = pixel_count
        .checked_mul(3)
        .ok_or(CoreError::ArithmeticOverflow)?;
    if rgb.len() != expected_rgb {
        return Err(PipelineError::Core(CoreError::InvalidConfig(
            "RGB buffer length does not match dimensions".to_owned(),
        )));
    }

    let mut y_plane = Vec::new();
    y_plane
        .try_reserve_exact(pixel_count)
        .map_err(|_| CoreError::OutOfMemory)?;
    for px in rgb.as_chunks::<3>().0 {
        let y = 0.2126 * px[0] + 0.7152 * px[1] + 0.0722 * px[2];
        y_plane.push(y);
    }

    let sigma = radius_centipx as f32 / 100.0;
    let mut delta = gaussian_blur_plane(&y_plane, dims, sigma)?;
    let t = f32::from(threshold) / 255.0;

    for (y, d) in y_plane.into_iter().zip(delta.iter_mut()) {
        let diff = y - *d;
        *d = if diff.abs() <= t {
            0.0
        } else {
            diff.signum() * (diff.abs() - t)
        };
    }

    Ok(delta)
}
