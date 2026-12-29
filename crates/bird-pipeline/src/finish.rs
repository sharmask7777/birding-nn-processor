//! End-to-end Finish pipeline: crop, tiled upscale, in-place detail/mask blend, and quantise.

#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::suboptimal_flops
)]

use bird_core::{CancelToken, CoreError, CropRect, ImageDims, ValidatedFinish};
use bird_io::{GrayMask, Rgb16Image};

use crate::detail::compute_detail_delta;
use crate::mask::prepare_mask_f32;
use crate::{PipelineError, PipelineProgress, PipelineStage, TileUpscaler, upscale_tiled};

fn crop_rgb16(input: &Rgb16Image, crop: CropRect) -> Result<Rgb16Image, PipelineError> {
    let crop_dims = ImageDims::new(crop.width, crop.height)?;
    let in_w = usize::try_from(input.dims.width()).map_err(|_| CoreError::ArithmeticOverflow)?;
    let crop_x = usize::try_from(crop.x).map_err(|_| CoreError::ArithmeticOverflow)?;
    let crop_y = usize::try_from(crop.y).map_err(|_| CoreError::ArithmeticOverflow)?;
    let crop_w = usize::try_from(crop.width).map_err(|_| CoreError::ArithmeticOverflow)?;
    let crop_h = usize::try_from(crop.height).map_err(|_| CoreError::ArithmeticOverflow)?;

    let out_len = crop_w
        .checked_mul(crop_h)
        .and_then(|v| v.checked_mul(3))
        .ok_or(CoreError::ArithmeticOverflow)?;
    let mut data = Vec::new();
    data.try_reserve_exact(out_len)
        .map_err(|_| CoreError::OutOfMemory)?;

    for row in 0..crop_h {
        let src_start = ((crop_y + row) * in_w + crop_x) * 3;
        let src_end = src_start + crop_w * 3;
        data.extend_from_slice(&input.pixels[src_start..src_end]);
    }

    Ok(Rgb16Image {
        dims: crop_dims,
        pixels: data,
    })
}

fn crop_mask(mask: &GrayMask, crop: CropRect) -> Result<GrayMask, PipelineError> {
    let crop_dims = ImageDims::new(crop.width, crop.height)?;
    let in_w = usize::try_from(mask.dims.width()).map_err(|_| CoreError::ArithmeticOverflow)?;
    let crop_x = usize::try_from(crop.x).map_err(|_| CoreError::ArithmeticOverflow)?;
    let crop_y = usize::try_from(crop.y).map_err(|_| CoreError::ArithmeticOverflow)?;
    let crop_w = usize::try_from(crop.width).map_err(|_| CoreError::ArithmeticOverflow)?;
    let crop_h = usize::try_from(crop.height).map_err(|_| CoreError::ArithmeticOverflow)?;

    let out_len = crop_w
        .checked_mul(crop_h)
        .ok_or(CoreError::ArithmeticOverflow)?;
    let mut data = Vec::new();
    data.try_reserve_exact(out_len)
        .map_err(|_| CoreError::OutOfMemory)?;

    for row in 0..crop_h {
        let src_start = (crop_y + row) * in_w + crop_x;
        let src_end = src_start + crop_w;
        data.extend_from_slice(&mask.data[src_start..src_end]);
    }

    Ok(GrayMask {
        dims: crop_dims,
        data,
    })
}

/// Runs the Finish pipeline on `input` according to `plan`.
///
/// Takes ownership of `upscaler` so the underlying ONNX/CoreML session is dropped
/// immediately after [`upscale_tiled`], before detail/mask/quantise buffers are allocated.
///
/// # Errors
///
/// Returns [`PipelineError::Cancelled`] when `cancel` is triggered,
/// [`PipelineError::InvalidMask`] if `mask` dimensions do not match `input.dims`,
/// or a model/output/allocation error from any stage.
#[allow(clippy::too_many_lines)]
pub fn finish_image(
    input: Rgb16Image,
    plan: &ValidatedFinish,
    mask: Option<GrayMask>,
    mut upscaler: Box<dyn TileUpscaler>,
    cancel: &CancelToken,
    progress: &mut dyn FnMut(PipelineProgress),
) -> Result<Rgb16Image, PipelineError> {
    if cancel.is_cancelled() {
        return Err(PipelineError::Cancelled);
    }

    if let Some(ref m) = mask
        && m.dims != input.dims
    {
        return Err(PipelineError::InvalidMask(format!(
            "mask dimensions {}x{} do not match input dimensions {}x{}",
            m.dims.width(),
            m.dims.height(),
            input.dims.width(),
            input.dims.height()
        )));
    }

    let cropped_input = crop_rgb16(&input, plan.crop)?;
    drop(input);

    let cropped_mask = match mask {
        Some(m) => {
            let cm = crop_mask(&m, plan.crop)?;
            drop(m);
            Some(cm)
        }
        None => None,
    };

    let tile = upscaler.tile();
    let scale = upscaler.scale();
    let mut image = upscale_tiled(
        &cropped_input,
        tile,
        scale,
        plan.config.overlap,
        upscaler.as_mut(),
        cancel,
        progress,
    )?;
    // Immediately release the ONNX/CoreML session before detail/mask/quantise buffers.
    drop(upscaler);
    drop(cropped_input);

    if cancel.is_cancelled() {
        return Err(PipelineError::Cancelled);
    }

    let detail = &plan.config.detail;
    if detail.amount > 0 {
        progress(PipelineProgress {
            stage: PipelineStage::Detail,
            done: 0,
            total: 1,
        });
        let delta = compute_detail_delta(
            &image.data,
            image.dims,
            detail.radius_centipx,
            detail.threshold,
        )?;
        progress(PipelineProgress {
            stage: PipelineStage::Detail,
            done: 1,
            total: 1,
        });

        if cancel.is_cancelled() {
            return Err(PipelineError::Cancelled);
        }

        let amount_f = f32::from(detail.amount) / 100.0;
        let (strength, feather_centipx) = plan
            .config
            .mask
            .as_ref()
            .map_or((100u8, 0u32), |m| (m.strength, m.feather_centipx));
        let strength_f = f32::from(strength) / 100.0;

        if let Some(cm) = cropped_mask {
            progress(PipelineProgress {
                stage: PipelineStage::Mask,
                done: 0,
                total: 1,
            });
            let mask_f32 = prepare_mask_f32(&cm, image.dims, feather_centipx)?;
            drop(cm);

            for (px, (&d, &m)) in image
                .data
                .as_chunks_mut::<3>()
                .0
                .iter_mut()
                .zip(delta.iter().zip(mask_f32.iter()))
            {
                let alpha = m.clamp(0.0, 1.0) * strength_f;
                let adj = alpha * amount_f * d;
                px[0] = (px[0] + adj).clamp(0.0, 1.0);
                px[1] = (px[1] + adj).clamp(0.0, 1.0);
                px[2] = (px[2] + adj).clamp(0.0, 1.0);
            }

            progress(PipelineProgress {
                stage: PipelineStage::Mask,
                done: 1,
                total: 1,
            });
        } else {
            for (px, &d) in image
                .data
                .as_chunks_mut::<3>()
                .0
                .iter_mut()
                .zip(delta.iter())
            {
                let adj = amount_f * d;
                px[0] = (px[0] + adj).clamp(0.0, 1.0);
                px[1] = (px[1] + adj).clamp(0.0, 1.0);
                px[2] = (px[2] + adj).clamp(0.0, 1.0);
            }
        }
    }

    if cancel.is_cancelled() {
        return Err(PipelineError::Cancelled);
    }

    progress(PipelineProgress {
        stage: PipelineStage::Quantising,
        done: 0,
        total: 1,
    });

    let mut out_data = Vec::new();
    out_data
        .try_reserve_exact(image.data.len())
        .map_err(|_| CoreError::OutOfMemory)?;
    for &x in &image.data {
        let clamped = x.clamp(0.0, 1.0);
        out_data.push((clamped * 65535.0 + 0.5).floor() as u16);
    }

    progress(PipelineProgress {
        stage: PipelineStage::Quantising,
        done: 1,
        total: 1,
    });

    Ok(Rgb16Image {
        dims: image.dims,
        pixels: out_data,
    })
}
