//! Validated TIFF and JPEG reading and atomic writing.

use std::fs::File;
use std::io::{self, Cursor, Read, Write};
use std::path::Path;

use bird_core::{ImageDims, TiffCompression};
use image::ColorType;
use image::codecs::jpeg::JpegEncoder;
use lcms2::{Intent, PixelFormat, Profile, Transform};
use sha2::{Digest, Sha256};
use tiff::ColorType as TiffColorType;
use tiff::decoder::{Decoder, DecodingResult, Limits as TiffLimits};
use tiff::encoder::TiffEncoder;
use tiff::encoder::colortype::RGB16;
use tiff::encoder::compression::{Compression, Deflate, Uncompressed};
use tiff::tags::{CompressionMethod, PhotometricInterpretation, SampleFormat, Tag};

use crate::atomic::{hex_lower, write_atomic_with_hash};
use crate::error::IoError;

/// Pixel count limits enforced before allocating decoded image buffers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IoLimits {
    /// Maximum allowed pixel count (`width * height`).
    pub max_pixels: u64,
}

/// 16-bit interleaved RGB image buffer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rgb16Image {
    /// Image dimensions.
    pub dims: ImageDims,
    /// Interleaved RGB samples with length `3 * width * height`.
    pub pixels: Vec<u16>,
}

impl Rgb16Image {
    /// Allocates an `Rgb16Image` filled with `pixel` using fallible reservation.
    ///
    /// # Errors
    ///
    /// Returns [`IoError::OutOfMemory`] if allocation fails or length overflows `usize`.
    pub fn filled(dims: ImageDims, pixel: [u16; 3]) -> Result<Self, IoError> {
        let count = dims
            .pixel_count()
            .checked_mul(3)
            .ok_or(IoError::OutOfMemory)?;
        let len = usize::try_from(count).map_err(|_| IoError::OutOfMemory)?;
        let mut pixels = Vec::new();
        pixels
            .try_reserve_exact(len)
            .map_err(|_| IoError::OutOfMemory)?;
        for _ in 0..dims.pixel_count() {
            pixels.extend_from_slice(&pixel);
        }
        Ok(Self { dims, pixels })
    }

    /// Constructs an `Rgb16Image` by calling `f(x, y, channel)` for every sample.
    ///
    /// # Errors
    ///
    /// Returns [`IoError::OutOfMemory`] if allocation fails or length overflows `usize`.
    pub fn from_fn(
        dims: ImageDims,
        mut f: impl FnMut(u32, u32, usize) -> u16,
    ) -> Result<Self, IoError> {
        let count = dims
            .pixel_count()
            .checked_mul(3)
            .ok_or(IoError::OutOfMemory)?;
        let len = usize::try_from(count).map_err(|_| IoError::OutOfMemory)?;
        let mut pixels = Vec::new();
        pixels
            .try_reserve_exact(len)
            .map_err(|_| IoError::OutOfMemory)?;
        for y in 0..dims.height() {
            for x in 0..dims.width() {
                for c in 0..3 {
                    pixels.push(f(x, y, c));
                }
            }
        }
        Ok(Self { dims, pixels })
    }
}

/// Optional preserved metadata carrier (EXIF/XMP/IPTC tags).
///
/// Excludes dimension, orientation, ICC profile, and strip/tile layout tags.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ImageMetadata {
    /// Raw XMP packet (TIFF tag 700), if present.
    pub xmp: Option<Vec<u8>>,
    /// Raw IPTC block (TIFF tag 33723), if present.
    pub iptc: Option<Vec<u8>>,
    /// Camera make (TIFF tag 271), if present.
    pub make: Option<String>,
    /// Camera model (TIFF tag 272), if present.
    pub model: Option<String>,
    /// `DateTime` string (TIFF tag 306), if present.
    pub datetime: Option<String>,
}

/// Returns whether the given TIFF compression mode is supported by the encoder.
pub const fn tiff_compression_supported(compression: TiffCompression) -> bool {
    matches!(
        compression,
        TiffCompression::None | TiffCompression::Deflate
    )
}

/// Reads TIFF dimensions from the header without decoding pixels or hashing the file.
///
/// # Errors
///
/// Returns [`IoError::UnsupportedLayout`], [`IoError::Core`], or [`IoError::Io`] on failure.
pub fn read_tiff_dims(path: &Path) -> Result<ImageDims, IoError> {
    let file = File::open(path)?;
    let mut decoder = Decoder::new(file)
        .map_err(|e| IoError::UnsupportedLayout(format!("invalid TIFF header: {e}")))?;
    let (w, h) = decoder
        .dimensions()
        .map_err(|e| IoError::UnsupportedLayout(format!("cannot read TIFF dimensions: {e}")))?;
    Ok(ImageDims::new(w, h)?)
}

/// Reads and validates a TIFF image, computing its SHA-256 digest in a single streaming read.
///
/// Accepts only 8- or 16-bit unsigned integer RGB TIFFs, chunky layout, no alpha,
/// single IFD, `Orientation = 1`, and either sRGB (validated by primaries and TRC via `lcms2`)
/// or untagged color profile.
///
/// # Errors
///
/// Returns [`IoError::UnsupportedProfile`], [`IoError::UnsupportedLayout`],
/// [`IoError::TooManyPixels`], [`IoError::OutOfMemory`], or [`IoError::Io`].
pub fn read_tiff_rgb16(
    path: &Path,
    limits: IoLimits,
) -> Result<(Rgb16Image, Option<ImageMetadata>, String), IoError> {
    let (bytes, sha256) = read_all_hashed(path)?;
    let (img, meta) = decode_tiff_bytes(&bytes, limits)?;
    Ok((img, meta, sha256))
}

/// Reads and validates a TIFF image without computing its SHA-256 digest (for previews).
///
/// # Errors
///
/// Returns [`IoError::UnsupportedProfile`], [`IoError::UnsupportedLayout`],
/// [`IoError::TooManyPixels`], [`IoError::OutOfMemory`], or [`IoError::Io`].
pub fn read_tiff_rgb16_unhashed(
    path: &Path,
    limits: IoLimits,
) -> Result<(Rgb16Image, Option<ImageMetadata>), IoError> {
    let bytes = std::fs::read(path)?;
    decode_tiff_bytes(&bytes, limits)
}

fn read_all_hashed(path: &Path) -> Result<(Vec<u8>, String), IoError> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut bytes = Vec::new();
    let mut buf = vec![0u8; 65536].into_boxed_slice();
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        if let Some(chunk) = buf.get(..n) {
            hasher.update(chunk);
            bytes.extend_from_slice(chunk);
        }
    }
    Ok((bytes, hex_lower(&hasher.finalize())))
}

fn decode_tiff_bytes(
    bytes: &[u8],
    limits: IoLimits,
) -> Result<(Rgb16Image, Option<ImageMetadata>), IoError> {
    let mut decoder = Decoder::new(Cursor::new(bytes))
        .map_err(|e| IoError::UnsupportedLayout(format!("invalid TIFF: {e}")))?
        .with_limits(tiff_limits_for(limits));

    if decoder.more_images() {
        return Err(IoError::UnsupportedLayout(
            "multi-IFD TIFFs are not supported".to_string(),
        ));
    }

    let (w, h) = decoder
        .dimensions()
        .map_err(|e| IoError::UnsupportedLayout(format!("cannot read TIFF dimensions: {e}")))?;
    let dims = ImageDims::new(w, h)?;
    if dims.pixel_count() > limits.max_pixels {
        return Err(IoError::TooManyPixels);
    }

    validate_tiff_layout(&mut decoder)?;

    if let Ok(Some(tag_val)) = decoder.find_tag(Tag::Unknown(34675)) {
        let icc_bytes = tag_val_to_bytes(tag_val)?;
        validate_srgb_icc(&icc_bytes)?;
    }

    let metadata = extract_metadata(&mut decoder);

    let result = decoder
        .read_image()
        .map_err(|e| IoError::UnsupportedLayout(format!("cannot decode TIFF pixels: {e}")))?;

    let expected_samples = usize::try_from(
        dims.pixel_count()
            .checked_mul(3)
            .ok_or(IoError::OutOfMemory)?,
    )
    .map_err(|_| IoError::OutOfMemory)?;

    let mut pixels = Vec::new();
    pixels
        .try_reserve_exact(expected_samples)
        .map_err(|_| IoError::OutOfMemory)?;

    match result {
        DecodingResult::U16(data) => {
            if data.len() != expected_samples {
                return Err(IoError::UnsupportedLayout(
                    "decoded sample count mismatch".to_string(),
                ));
            }
            pixels.extend_from_slice(&data);
        }
        DecodingResult::U8(data) => {
            if data.len() != expected_samples {
                return Err(IoError::UnsupportedLayout(
                    "decoded sample count mismatch".to_string(),
                ));
            }
            for &v in &data {
                pixels.push(u16::from(v) * 257);
            }
        }
        _ => {
            return Err(IoError::UnsupportedLayout(
                "only 8-bit and 16-bit unsigned integer RGB TIFFs are supported".to_string(),
            ));
        }
    }

    Ok((Rgb16Image { dims, pixels }, metadata))
}

fn tag_val_to_bytes(val: tiff::decoder::ifd::Value) -> Result<Vec<u8>, IoError> {
    match val {
        tiff::decoder::ifd::Value::Byte(b) => Ok(vec![b]),
        tiff::decoder::ifd::Value::List(items) => {
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                match item {
                    tiff::decoder::ifd::Value::Byte(b) => out.push(b),
                    tiff::decoder::ifd::Value::Unsigned(u) => {
                        out.push(u8::try_from(u).map_err(|_| {
                            IoError::UnsupportedProfile("ICC byte out of range".to_string())
                        })?);
                    }
                    tiff::decoder::ifd::Value::UnsignedBig(u) => {
                        out.push(u8::try_from(u).map_err(|_| {
                            IoError::UnsupportedProfile("ICC byte out of range".to_string())
                        })?);
                    }
                    _ => {
                        return Err(IoError::UnsupportedProfile(
                            "unexpected ICC tag value type".to_string(),
                        ));
                    }
                }
            }
            Ok(out)
        }
        other => other
            .into_u8_vec()
            .map_err(|e| IoError::UnsupportedProfile(format!("cannot read ICC profile tag: {e}"))),
    }
}

fn validate_tiff_layout<R: Read + io::Seek>(decoder: &mut Decoder<R>) -> Result<(), IoError> {
    let color_type = decoder
        .colortype()
        .map_err(|e| IoError::UnsupportedLayout(format!("cannot read color type: {e}")))?;
    match color_type {
        TiffColorType::RGB(8 | 16) => {}
        other => {
            return Err(IoError::UnsupportedLayout(format!(
                "expected 8-bit or 16-bit RGB, got {other:?}"
            )));
        }
    }

    if let Ok(val) = decoder.get_tag_u32(Tag::PhotometricInterpretation)
        && PhotometricInterpretation::from_u16(u16::try_from(val).unwrap_or(u16::MAX))
            != Some(PhotometricInterpretation::RGB)
    {
        return Err(IoError::UnsupportedLayout(format!(
            "PhotometricInterpretation must be RGB (2), got {val}"
        )));
    }

    if let Ok(spp) = decoder.get_tag_u32(Tag::SamplesPerPixel)
        && spp != 3
    {
        return Err(IoError::UnsupportedLayout(format!(
            "SamplesPerPixel must be 3 (no alpha), got {spp}"
        )));
    }

    if let Ok(formats) = decoder.get_tag_u32_vec(Tag::SampleFormat)
        && formats.iter().any(|&f| {
            SampleFormat::from_u16(u16::try_from(f).unwrap_or(0)) != Some(SampleFormat::Uint)
        })
    {
        return Err(IoError::UnsupportedLayout(
            "SampleFormat must be UnsignedInteger (1)".to_string(),
        ));
    }

    if let Ok(planar) = decoder.get_tag_u32(Tag::PlanarConfiguration)
        && planar != 1
    {
        return Err(IoError::UnsupportedLayout(format!(
            "PlanarConfiguration must be Chunky (1), got {planar}"
        )));
    }

    if let Ok(orientation) = decoder.get_tag_u32(Tag::Orientation)
        && orientation != 1
    {
        return Err(IoError::UnsupportedLayout(format!(
            "Orientation must be 1 (got {orientation}); export baked orientation from darktable"
        )));
    }

    if let Ok(comp) = decoder.get_tag_u32(Tag::Compression)
        && !matches!(
            CompressionMethod::from_u16(u16::try_from(comp).unwrap_or(0)),
            Some(
                CompressionMethod::None
                    | CompressionMethod::Deflate
                    | CompressionMethod::ModernJPEG
                    | CompressionMethod::LZW
            )
        )
    {
        return Err(IoError::UnsupportedLayout(format!(
            "unsupported TIFF compression method {comp}"
        )));
    }

    Ok(())
}

fn extract_metadata<R: Read + io::Seek>(decoder: &mut Decoder<R>) -> Option<ImageMetadata> {
    let xmp = decoder.get_tag_u8_vec(Tag::Unknown(700)).ok();
    let iptc = decoder.get_tag_u8_vec(Tag::Unknown(33723)).ok();
    let make = decoder.get_tag_ascii_string(Tag::Make).ok();
    let model = decoder.get_tag_ascii_string(Tag::Model).ok();
    let datetime = decoder.get_tag_ascii_string(Tag::DateTime).ok();

    if xmp.is_none() && iptc.is_none() && make.is_none() && model.is_none() && datetime.is_none() {
        None
    } else {
        Some(ImageMetadata {
            xmp,
            iptc,
            make,
            model,
            datetime,
        })
    }
}

/// Validates an ICC profile against sRGB primaries and TRC using `lcms2`.
///
/// Never checks description substrings such as `"sRGB"`. Rejects Linear sRGB
/// (midtone 0.5 maps to ~0.5 instead of ~0.214) and wide-gamut profiles such
/// as Display P3 or Adobe RGB.
///
/// # Errors
///
/// Returns [`IoError::UnsupportedProfile`] if the profile cannot be parsed or does not match sRGB.
pub(crate) fn validate_srgb_icc(icc_bytes: &[u8]) -> Result<(), IoError> {
    const TOL: f64 = 0.015;
    let profile = Profile::new_icc(icc_bytes)
        .map_err(|e| IoError::UnsupportedProfile(format!("invalid ICC profile: {e}")))?;

    // Check against CIE XYZ via RelativeColorimetric to verify both primaries and TRC.
    let xyz = Profile::new_xyz();
    let srgb = Profile::new_srgb();

    let test_samples: [[f64; 3]; 4] = [
        [1.0, 0.0, 0.0], // red primary
        [0.0, 1.0, 0.0], // green primary
        [0.0, 0.0, 1.0], // blue primary
        [0.5, 0.5, 0.5], // midtone TRC check (~0.214 linear for sRGB, ~0.5 for Linear sRGB)
    ];

    let xform_cand = Transform::new(
        &profile,
        PixelFormat::RGB_DBL,
        &xyz,
        PixelFormat::XYZ_DBL,
        Intent::RelativeColorimetric,
    )
    .map_err(|e| IoError::UnsupportedProfile(format!("cannot create ICC transform: {e}")))?;

    let xform_ref = Transform::new(
        &srgb,
        PixelFormat::RGB_DBL,
        &xyz,
        PixelFormat::XYZ_DBL,
        Intent::RelativeColorimetric,
    )
    .map_err(|e| IoError::UnsupportedProfile(format!("cannot create sRGB transform: {e}")))?;

    let mut cand_out = [[0.0_f64; 3]; 4];
    let mut ref_out = [[0.0_f64; 3]; 4];

    xform_cand.transform_pixels(&test_samples, &mut cand_out);
    xform_ref.transform_pixels(&test_samples, &mut ref_out);

    for (idx, (c, r)) in cand_out.iter().zip(ref_out.iter()).enumerate() {
        for ch in 0..3 {
            if (c[ch] - r[ch]).abs() > TOL {
                return Err(IoError::UnsupportedProfile(format!(
                    "ICC profile does not match sRGB primaries/TRC (sample {idx} channel {ch}: got {:.4}, expected {:.4})",
                    c[ch], r[ch]
                )));
            }
        }
    }

    Ok(())
}

pub(crate) fn tiff_limits_for(limits: IoLimits) -> TiffLimits {
    let mut tl = TiffLimits::default();
    let max_bytes = limits
        .max_pixels
        .saturating_mul(3)
        .saturating_mul(2)
        .saturating_add(16 * 1024 * 1024);
    tl.decoding_buffer_size = usize::try_from(max_bytes).unwrap_or(usize::MAX);
    tl.ifd_value_size = 64 * 1024 * 1024;
    tl.intermediate_buffer_size = tl.decoding_buffer_size;
    tl
}

/// Atomically writes a 16-bit RGB TIFF with an embedded sRGB ICC profile.
///
/// Returns `(output_sha256, metadata_preserved)`.
///
/// # Errors
///
/// Returns [`IoError::UnsupportedCompression`] if `compression` is not supported,
/// [`IoError::OutputExists`] when `!overwrite` and the destination exists,
/// [`IoError::UnsupportedFilesystem`] on filesystems without no-clobber rename,
/// or [`IoError::Io`] on write failure.
pub fn write_tiff_rgb16_atomic(
    path: &Path,
    image: &Rgb16Image,
    metadata: Option<&ImageMetadata>,
    compression: TiffCompression,
    overwrite: bool,
) -> Result<(String, bool), IoError> {
    let srgb_icc = Profile::new_srgb()
        .icc()
        .map_err(|e| IoError::UnsupportedProfile(format!("cannot encode sRGB ICC: {e}")))?;

    write_atomic_with_hash(path, overwrite, |writer| {
        let mut buf = Cursor::new(Vec::new());
        let mut encoder =
            TiffEncoder::new(&mut buf).map_err(|e| IoError::Io(io::Error::other(e.to_string())))?;
        let metadata_preserved = match compression {
            TiffCompression::None => {
                write_tiff_with_compression(&mut encoder, image, metadata, &srgb_icc, Uncompressed)?
            }
            TiffCompression::Deflate => write_tiff_with_compression(
                &mut encoder,
                image,
                metadata,
                &srgb_icc,
                Deflate::default(),
            )?,
        };

        writer.write_all(&buf.into_inner())?;
        Ok(metadata_preserved)
    })
}

fn write_tiff_with_compression<W: Write + io::Seek, C: Compression>(
    encoder: &mut TiffEncoder<W>,
    image: &Rgb16Image,
    metadata: Option<&ImageMetadata>,
    srgb_icc: &[u8],
    compression: C,
) -> Result<bool, IoError> {
    let mut tiff_img = encoder
        .new_image_with_compression::<RGB16, C>(
            image.dims.width(),
            image.dims.height(),
            compression,
        )
        .map_err(|e| IoError::Io(io::Error::other(e.to_string())))?;

    tiff_img
        .encoder()
        .write_tag(Tag::Unknown(34675), srgb_icc)
        .map_err(|e| IoError::Io(io::Error::other(e.to_string())))?;

    let metadata_preserved = write_optional_metadata(&mut tiff_img, metadata);

    tiff_img
        .write_data(&image.pixels)
        .map_err(|e| IoError::Io(io::Error::other(e.to_string())))?;

    Ok(metadata_preserved)
}

fn write_optional_metadata<W: Write + io::Seek, C: Compression>(
    tiff_img: &mut tiff::encoder::ImageEncoder<'_, W, RGB16, tiff::encoder::TiffKindStandard, C>,
    metadata: Option<&ImageMetadata>,
) -> bool {
    let Some(meta) = metadata else {
        return true;
    };

    let mut preserved = true;
    if let Some(ref xmp) = meta.xmp {
        preserved &= tiff_img
            .encoder()
            .write_tag(Tag::Unknown(700), xmp.as_slice())
            .is_ok();
    }
    if let Some(ref iptc) = meta.iptc {
        preserved &= tiff_img
            .encoder()
            .write_tag(Tag::Unknown(33723), iptc.as_slice())
            .is_ok();
    }
    if let Some(ref make) = meta.make {
        preserved &= tiff_img
            .encoder()
            .write_tag(Tag::Make, make.as_str())
            .is_ok();
    }
    if let Some(ref model) = meta.model {
        preserved &= tiff_img
            .encoder()
            .write_tag(Tag::Model, model.as_str())
            .is_ok();
    }
    if let Some(ref dt) = meta.datetime {
        preserved &= tiff_img
            .encoder()
            .write_tag(Tag::DateTime, dt.as_str())
            .is_ok();
    }
    preserved
}

/// Atomically writes an 8-bit RGB JPEG (4:4:4 chroma subsampling) converted from `Rgb16Image`.
///
/// Uses `((u32::from(v) + 128) / 257) as u8` so `v = 65535` never overflows.
/// Quality is clamped to `85..=100`.
///
/// Returns `(output_sha256, metadata_preserved)`.
///
/// # Errors
///
/// Returns [`IoError::OutOfMemory`], [`IoError::OutputExists`],
/// [`IoError::UnsupportedFilesystem`], or [`IoError::Io`].
pub fn write_jpeg_rgb8_atomic(
    path: &Path,
    image: &Rgb16Image,
    _metadata: Option<&ImageMetadata>,
    quality: u8,
    overwrite: bool,
) -> Result<(String, bool), IoError> {
    let q = quality.clamp(85, 100);
    let mut rgb8 = Vec::new();
    rgb8.try_reserve_exact(image.pixels.len())
        .map_err(|_| IoError::OutOfMemory)?;
    for &v in &image.pixels {
        #[allow(clippy::cast_possible_truncation)]
        rgb8.push(((u32::from(v) + 128) / 257) as u8);
    }

    let srgb_icc = Profile::new_srgb()
        .icc()
        .map_err(|e| IoError::UnsupportedProfile(format!("cannot encode sRGB ICC: {e}")))?;

    write_atomic_with_hash(path, overwrite, |writer| {
        let mut jpeg_buf = Vec::new();
        {
            let mut encoder = JpegEncoder::new_with_quality(&mut jpeg_buf, q);
            encoder
                .encode(
                    &rgb8,
                    image.dims.width(),
                    image.dims.height(),
                    ColorType::Rgb8.into(),
                )
                .map_err(|e| IoError::Io(io::Error::other(e.to_string())))?;
        }
        let with_icc = inject_jpeg_icc_app2(&jpeg_buf, &srgb_icc);
        writer.write_all(&with_icc)?;
        // JPEG encoder does not currently embed EXIF/XMP/IPTC tags from ImageMetadata.
        Ok(false)
    })
}

/// Inserts an `ICC_PROFILE` APP2 segment immediately after the JPEG SOI marker (`FF D8`).
fn inject_jpeg_icc_app2(jpeg: &[u8], icc: &[u8]) -> Vec<u8> {
    if jpeg.len() < 2 || jpeg[0] != 0xFF || jpeg[1] != 0xD8 {
        return jpeg.to_vec();
    }
    let header = b"ICC_PROFILE\0\x01\x01";
    let payload_len = header.len().saturating_add(icc.len());
    let Ok(seg_len) = u16::try_from(payload_len.saturating_add(2)) else {
        return jpeg.to_vec();
    };
    let mut out = Vec::with_capacity(jpeg.len().saturating_add(payload_len).saturating_add(4));
    out.extend_from_slice(&jpeg[..2]);
    out.extend_from_slice(&[0xFF, 0xE2]);
    out.extend_from_slice(&seg_len.to_be_bytes());
    out.extend_from_slice(header);
    out.extend_from_slice(icc);
    out.extend_from_slice(&jpeg[2..]);
    out
}
