//! Validated JPEG reading and unified Finish input dispatch.

use std::fs::File;
use std::io::{Cursor, Read};
use std::path::Path;

use bird_core::ImageDims;
use image::codecs::jpeg::JpegDecoder;
use image::{ColorType, DynamicImage, ImageDecoder, ImageFormat, ImageReader, Limits};
use sha2::{Digest, Sha256};

use crate::atomic::hex_lower;
use crate::error::IoError;
use crate::tiff_io::{ImageMetadata, IoLimits, Rgb16Image, read_tiff_dims, read_tiff_rgb16};

/// Reads JPEG dimensions from the header without decoding pixels or hashing the file.
///
/// # Errors
///
/// Returns [`IoError::UnsupportedLayout`], [`IoError::Core`], or [`IoError::Io`] on failure.
pub fn read_jpeg_dims(path: &Path) -> Result<ImageDims, IoError> {
    let file = File::open(path)?;
    let mut reader = ImageReader::new(std::io::BufReader::new(file));
    reader.set_format(ImageFormat::Jpeg);
    let (w, h) = reader
        .into_dimensions()
        .map_err(|e| IoError::UnsupportedLayout(format!("invalid JPEG header: {e}")))?;
    Ok(ImageDims::new(w, h)?)
}

fn decode_jpeg_bytes(
    bytes: &[u8],
    limits: IoLimits,
) -> Result<(Rgb16Image, Option<ImageMetadata>), IoError> {
    let mut decoder = JpegDecoder::new(Cursor::new(bytes))
        .map_err(|e| IoError::UnsupportedLayout(format!("invalid JPEG header: {e}")))?;
    let (w, h) = decoder.dimensions();
    let dims = ImageDims::new(w, h)?;
    if dims.pixel_count() > limits.max_pixels {
        return Err(IoError::TooManyPixels);
    }

    if decoder.color_type() != ColorType::Rgb8 {
        return Err(IoError::UnsupportedLayout(format!(
            "unsupported JPEG color type {:?}; expected 8-bit RGB",
            decoder.color_type()
        )));
    }

    let max_alloc = limits.max_pixels.saturating_mul(3);
    let mut img_limits = Limits::default();
    img_limits.max_image_width = Some(w);
    img_limits.max_image_height = Some(h);
    img_limits.max_alloc = Some(max_alloc);
    decoder
        .set_limits(img_limits)
        .map_err(|e| IoError::UnsupportedLayout(format!("JPEG exceeds decode limits: {e}")))?;

    let image = DynamicImage::from_decoder(decoder)
        .map_err(|e| IoError::UnsupportedLayout(format!("JPEG decode failed: {e}")))?;
    let rgb = match image {
        DynamicImage::ImageRgb8(buf) => buf,
        other => {
            return Err(IoError::UnsupportedLayout(format!(
                "unsupported JPEG color type {:?}; expected 8-bit RGB",
                other.color()
            )));
        }
    };

    let sample_count = dims
        .pixel_count()
        .checked_mul(3)
        .ok_or(IoError::OutOfMemory)?;
    let len = usize::try_from(sample_count).map_err(|_| IoError::OutOfMemory)?;
    let mut pixels = Vec::new();
    pixels
        .try_reserve_exact(len)
        .map_err(|_| IoError::OutOfMemory)?;
    for sample in rgb.as_raw() {
        pixels.push(u16::from(*sample) * 257);
    }

    Ok((Rgb16Image { dims, pixels }, None))
}

/// Reads a JPEG file into an [`Rgb16Image`] in a single pass, computing its SHA-256 hash.
///
/// 8-bit RGB samples are expanded to 16-bit via `u16::from(v) * 257`.
/// Non-RGB and oversized images are rejected before full pixel allocation.
///
/// # Errors
///
/// Returns [`IoError::TooManyPixels`], [`IoError::UnsupportedLayout`],
/// [`IoError::OutOfMemory`], [`IoError::Core`], or [`IoError::Io`] on failure.
pub fn read_jpeg_rgb16(
    path: &Path,
    limits: IoLimits,
) -> Result<(Rgb16Image, Option<ImageMetadata>, String), IoError> {
    let mut file = File::open(path)?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;
    let sha256 = hex_lower(&Sha256::digest(&bytes));
    let (img, meta) = decode_jpeg_bytes(&bytes, limits)?;
    Ok((img, meta, sha256))
}

/// Reads a JPEG file into an [`Rgb16Image`] without computing its SHA-256 hash.
///
/// # Errors
///
/// Returns [`IoError::TooManyPixels`], [`IoError::UnsupportedLayout`],
/// [`IoError::OutOfMemory`], [`IoError::Core`], or [`IoError::Io`] on failure.
pub fn read_jpeg_rgb16_unhashed(
    path: &Path,
    limits: IoLimits,
) -> Result<(Rgb16Image, Option<ImageMetadata>), IoError> {
    let mut file = File::open(path)?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;
    decode_jpeg_bytes(&bytes, limits)
}

/// Returns `true` if `path` has a `.jpg` or `.jpeg` extension (case-insensitive).
#[must_use]
pub fn is_jpeg_path(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("jpg") || e.eq_ignore_ascii_case("jpeg"))
}

/// Reads image dimensions for a Finish input (`.tif`/`.tiff` or `.jpg`/`.jpeg`).
///
/// # Errors
///
/// Returns [`IoError::UnsupportedLayout`] for unsupported extensions or invalid headers.
pub fn read_finish_dims(path: &Path) -> Result<ImageDims, IoError> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase);
    match ext.as_deref() {
        Some("tif" | "tiff") => read_tiff_dims(path),
        Some("jpg" | "jpeg") => read_jpeg_dims(path),
        _ => Err(IoError::UnsupportedLayout(format!(
            "unsupported Finish input extension for {}",
            path.display()
        ))),
    }
}

/// Reads a Finish input (`.tif`/`.tiff` or `.jpg`/`.jpeg`) into an [`Rgb16Image`]
/// with optional metadata and SHA-256 digest.
///
/// # Errors
///
/// Returns [`IoError`] on unsupported extension, invalid layout, limit violation, or I/O error.
pub fn read_finish_input(
    path: &Path,
    limits: IoLimits,
) -> Result<(Rgb16Image, Option<ImageMetadata>, String), IoError> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase);
    match ext.as_deref() {
        Some("tif" | "tiff") => read_tiff_rgb16(path, limits),
        Some("jpg" | "jpeg") => read_jpeg_rgb16(path, limits),
        _ => Err(IoError::UnsupportedLayout(format!(
            "unsupported Finish input extension for {}",
            path.display()
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tiff_io::{write_jpeg_rgb8_atomic, write_tiff_rgb16_atomic};
    use bird_core::TiffCompression;
    use tempfile::tempdir;

    fn make_solid_rgb16(w: u32, h: u32, pixel: [u16; 3]) -> Rgb16Image {
        let dims = ImageDims::new(w, h).unwrap();
        Rgb16Image::filled(dims, pixel).unwrap()
    }

    #[test]
    fn jpeg_roundtrip_expands_8bit_by_257() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("solid.jpg");
        let src = make_solid_rgb16(8, 8, [0, 32896, 65535]);
        write_jpeg_rgb8_atomic(&path, &src, None, 100, true).unwrap();

        let limits = IoLimits { max_pixels: 1024 };
        let (decoded, meta, sha) = read_jpeg_rgb16(&path, limits).unwrap();
        assert!(meta.is_none());
        assert_eq!(sha.len(), 64);
        assert_eq!(decoded.dims, ImageDims::new(8, 8).unwrap());
        assert_eq!(decoded.pixels.len(), 8 * 8 * 3);
        // Every 16-bit value came from u16::from(v) * 257, so it must be divisible by 257.
        for &v in &decoded.pixels {
            assert_eq!(v % 257, 0);
        }

        let (unhashed, _) = read_jpeg_rgb16_unhashed(&path, limits).unwrap();
        assert_eq!(unhashed, decoded);
    }

    #[test]
    fn jpeg_rejects_oversize() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("big.jpg");
        let src = make_solid_rgb16(8, 8, [1000, 2000, 3000]);
        write_jpeg_rgb8_atomic(&path, &src, None, 95, true).unwrap();

        let err = read_jpeg_rgb16(&path, IoLimits { max_pixels: 16 }).unwrap_err();
        assert!(matches!(err, IoError::TooManyPixels));
    }

    #[test]
    fn jpeg_rejects_corrupt_file() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("corrupt.jpg");
        std::fs::write(&path, b"not a jpeg file at all").unwrap();

        assert!(read_jpeg_dims(&path).is_err());
        assert!(read_jpeg_rgb16(&path, IoLimits { max_pixels: 1024 }).is_err());
    }

    #[test]
    fn read_finish_dims_dispatches_tiff_and_jpeg() {
        let dir = tempdir().unwrap();
        let jpg_path = dir.path().join("a.jpg");
        let tif_path = dir.path().join("b.tif");
        let img = make_solid_rgb16(12, 6, [10000, 20000, 30000]);
        write_jpeg_rgb8_atomic(&jpg_path, &img, None, 95, true).unwrap();
        write_tiff_rgb16_atomic(&tif_path, &img, None, TiffCompression::None, true).unwrap();

        assert_eq!(
            read_finish_dims(&jpg_path).unwrap(),
            ImageDims::new(12, 6).unwrap()
        );
        assert_eq!(
            read_finish_dims(&tif_path).unwrap(),
            ImageDims::new(12, 6).unwrap()
        );
        assert!(read_finish_dims(&dir.path().join("c.png")).is_err());
    }
}
