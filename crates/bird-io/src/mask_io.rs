//! Validated PNG/TIFF grayscale mask decoding.

use std::io::Cursor;
use std::path::Path;

use bird_core::ImageDims;
use image::{ImageFormat, ImageReader, Limits as ImageLimits};
use sha2::{Digest, Sha256};
use tiff::ColorType as TiffColorType;
use tiff::decoder::{Decoder, DecodingResult};

use crate::atomic::hex_lower;
use crate::error::IoError;
use crate::tiff_io::{IoLimits, tiff_limits_for};

/// Single-channel 8-bit grayscale mask (`0..=255`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GrayMask {
    /// Mask dimensions.
    pub dims: ImageDims,
    /// Row-major mask samples with length `width * height`.
    pub data: Vec<u8>,
}

/// Reads a PNG or TIFF mask, normalizing 8/16-bit values to `u8`, converting RGB
/// to BT.709 luma, and ignoring any alpha channel.
///
/// Enforces pixel limits before allocating decoded buffers. Returns `(mask, mask_sha256)`.
///
/// # Errors
///
/// Returns [`IoError::TooManyPixels`], [`IoError::UnsupportedLayout`],
/// [`IoError::OutOfMemory`], or [`IoError::Io`].
pub fn read_mask(path: &Path, limits: IoLimits) -> Result<(GrayMask, String), IoError> {
    let bytes = std::fs::read(path)?;
    let sha256 = hex_lower(&Sha256::digest(&bytes));

    let format = image::guess_format(&bytes).ok();
    let mask = match format {
        Some(ImageFormat::Tiff) => decode_tiff_mask(&bytes, limits)?,
        Some(ImageFormat::Png) => decode_png_mask(&bytes, limits)?,
        _ => {
            return Err(IoError::UnsupportedLayout(
                "mask must be a PNG or TIFF file".to_string(),
            ));
        }
    };

    Ok((mask, sha256))
}

fn decode_png_mask(bytes: &[u8], limits: IoLimits) -> Result<GrayMask, IoError> {
    let mut reader = ImageReader::with_format(Cursor::new(bytes), ImageFormat::Png);
    let mut img_limits = ImageLimits::default();
    let max_alloc = limits
        .max_pixels
        .saturating_mul(8)
        .saturating_add(16 * 1024 * 1024);
    img_limits.max_alloc = Some(max_alloc);
    reader.limits(img_limits.clone());

    let (w, h) = reader
        .into_dimensions()
        .map_err(|e| IoError::UnsupportedLayout(format!("invalid PNG mask header: {e}")))?;
    let dims = ImageDims::new(w, h)?;
    if dims.pixel_count() > limits.max_pixels {
        return Err(IoError::TooManyPixels);
    }

    let mut reader = ImageReader::with_format(Cursor::new(bytes), ImageFormat::Png);
    reader.limits(img_limits);
    let dyn_img = reader
        .decode()
        .map_err(|e| IoError::UnsupportedLayout(format!("cannot decode PNG mask: {e}")))?;

    let mut data = Vec::new();
    let len = usize::try_from(dims.pixel_count()).map_err(|_| IoError::OutOfMemory)?;
    data.try_reserve_exact(len)
        .map_err(|_| IoError::OutOfMemory)?;

    match dyn_img {
        image::DynamicImage::ImageLuma8(buf) => data.extend_from_slice(buf.as_raw()),
        image::DynamicImage::ImageLumaA8(buf) => {
            for px in buf.pixels() {
                data.push(px.0[0]);
            }
        }
        image::DynamicImage::ImageLuma16(buf) => {
            for &v in buf.as_raw() {
                data.push(u16_to_u8(v));
            }
        }
        image::DynamicImage::ImageLumaA16(buf) => {
            for px in buf.pixels() {
                data.push(u16_to_u8(px.0[0]));
            }
        }
        image::DynamicImage::ImageRgb8(buf) => {
            for px in buf.pixels() {
                data.push(bt709_luma_u8(px.0[0], px.0[1], px.0[2]));
            }
        }
        image::DynamicImage::ImageRgba8(buf) => {
            for px in buf.pixels() {
                data.push(bt709_luma_u8(px.0[0], px.0[1], px.0[2]));
            }
        }
        image::DynamicImage::ImageRgb16(buf) => {
            for px in buf.pixels() {
                data.push(bt709_luma_u16(px.0[0], px.0[1], px.0[2]));
            }
        }
        image::DynamicImage::ImageRgba16(buf) => {
            for px in buf.pixels() {
                data.push(bt709_luma_u16(px.0[0], px.0[1], px.0[2]));
            }
        }
        _ => {
            let rgb = dyn_img.to_rgb8();
            for px in rgb.pixels() {
                data.push(bt709_luma_u8(px.0[0], px.0[1], px.0[2]));
            }
        }
    }

    Ok(GrayMask { dims, data })
}

fn decode_tiff_mask(bytes: &[u8], limits: IoLimits) -> Result<GrayMask, IoError> {
    let mut decoder = Decoder::new(Cursor::new(bytes))
        .map_err(|e| IoError::UnsupportedLayout(format!("invalid TIFF mask: {e}")))?
        .with_limits(tiff_limits_for(limits));

    let (w, h) = decoder
        .dimensions()
        .map_err(|e| IoError::UnsupportedLayout(format!("cannot read TIFF mask dims: {e}")))?;
    let dims = ImageDims::new(w, h)?;
    if dims.pixel_count() > limits.max_pixels {
        return Err(IoError::TooManyPixels);
    }

    let color_type = decoder
        .colortype()
        .map_err(|e| IoError::UnsupportedLayout(format!("cannot read mask color type: {e}")))?;
    let result = decoder
        .read_image()
        .map_err(|e| IoError::UnsupportedLayout(format!("cannot decode TIFF mask: {e}")))?;

    let len = usize::try_from(dims.pixel_count()).map_err(|_| IoError::OutOfMemory)?;
    let mut data = Vec::new();
    data.try_reserve_exact(len)
        .map_err(|_| IoError::OutOfMemory)?;

    match (color_type, result) {
        (TiffColorType::Gray(8), DecodingResult::U8(v)) => data.extend_from_slice(&v),
        (TiffColorType::Gray(16), DecodingResult::U16(v)) => {
            for &s in &v {
                data.push(u16_to_u8(s));
            }
        }
        (TiffColorType::GrayA(8), DecodingResult::U8(v)) => {
            for chunk in v.as_chunks::<2>().0 {
                data.push(chunk[0]);
            }
        }
        (TiffColorType::GrayA(16), DecodingResult::U16(v)) => {
            for chunk in v.as_chunks::<2>().0 {
                data.push(u16_to_u8(chunk[0]));
            }
        }
        (TiffColorType::RGB(8), DecodingResult::U8(v)) => {
            for chunk in v.as_chunks::<3>().0 {
                data.push(bt709_luma_u8(chunk[0], chunk[1], chunk[2]));
            }
        }
        (TiffColorType::RGBA(8), DecodingResult::U8(v)) => {
            for chunk in v.as_chunks::<4>().0 {
                data.push(bt709_luma_u8(chunk[0], chunk[1], chunk[2]));
            }
        }
        (TiffColorType::RGB(16), DecodingResult::U16(v)) => {
            for chunk in v.as_chunks::<3>().0 {
                data.push(bt709_luma_u16(chunk[0], chunk[1], chunk[2]));
            }
        }
        (TiffColorType::RGBA(16), DecodingResult::U16(v)) => {
            for chunk in v.as_chunks::<4>().0 {
                data.push(bt709_luma_u16(chunk[0], chunk[1], chunk[2]));
            }
        }
        _ => {
            return Err(IoError::UnsupportedLayout(format!(
                "unsupported TIFF mask color type: {color_type:?}"
            )));
        }
    }

    Ok(GrayMask { dims, data })
}

#[inline]
#[allow(clippy::cast_possible_truncation)]
const fn u16_to_u8(v: u16) -> u8 {
    ((v as u32 + 128) / 257) as u8
}

#[inline]
#[allow(clippy::cast_possible_truncation)]
const fn bt709_luma_u8(r: u8, g: u8, b: u8) -> u8 {
    // BT.709: 0.2126 R + 0.7152 G + 0.0722 B, scaled by 10000.
    let y = 2126u32 * r as u32 + 7152u32 * g as u32 + 722u32 * b as u32;
    ((y + 5000) / 10000) as u8
}

#[inline]
#[allow(clippy::cast_possible_truncation)]
const fn bt709_luma_u16(r: u16, g: u16, b: u16) -> u8 {
    let y = 2126u64 * r as u64 + 7152u64 * g as u64 + 722u64 * b as u64;
    let v16 = ((y + 5000) / 10000) as u16;
    u16_to_u8(v16)
}
