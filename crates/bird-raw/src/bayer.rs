//! Bayer CFA pattern types, camera profiles, metadata validation, and RGGB normalization.

use bird_core::ImageDims;

use crate::error::RawError;

/// How the active-area crop is determined for a supported camera profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActiveAreaMode {
    /// Use the active-area rectangle reported by the decoder.
    DecoderActiveArea,
}

/// Descriptor for a supported camera body.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CameraProfile {
    /// Camera manufacturer string (exact match, case-insensitive).
    pub make: &'static str,
    /// Camera model string (exact match, case-insensitive).
    pub model: &'static str,
    /// Expected lowercase file extension without leading dot.
    pub ext: &'static str,
    /// Active-area crop strategy.
    pub active_area_mode: ActiveAreaMode,
}

/// Supported cameras in v1.
pub const CAMERA_PROFILES: &[CameraProfile] = &[CameraProfile {
    make: "Canon",
    model: "Canon EOS R7",
    ext: "cr3",
    active_area_mode: ActiveAreaMode::DecoderActiveArea,
}];

/// 2×2 Bayer CFA pattern at the top-left corner of the frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CfaPattern {
    /// Red, Green / Green, Blue.
    Rggb,
    /// Blue, Green / Green, Red.
    Bggr,
    /// Green, Red / Blue, Green.
    Grbg,
    /// Green, Blue / Red, Green.
    Gbrg,
}

/// Placeholder for post-colour-gate lens/exposure EXIF metadata.
#[derive(Debug, Clone, Default)]
pub struct ExtraExif;

/// Colour and identification metadata extracted from a RAW file.
#[derive(Debug, Clone)]
pub struct RawMetadata {
    /// Camera manufacturer.
    pub make: String,
    /// Camera model.
    pub model: String,
    /// DNG `UniqueCameraModel` value.
    pub unique_camera_model: String,
    /// TIFF/EXIF orientation tag (1–8).
    pub orientation: u16,
    /// Capture timestamp formatted as `"YYYY:MM:DD HH:MM:SS"` when present.
    pub datetime: Option<String>,
    /// Primary XYZ→Camera colour matrix.
    pub color_matrix1: [[f32; 3]; 3],
    /// Optional secondary XYZ→Camera colour matrix.
    pub color_matrix2: Option<[[f32; 3]; 3]>,
    /// DNG `CalibrationIlluminant1` code.
    pub illuminant1: u16,
    /// Optional DNG `CalibrationIlluminant2` code.
    pub illuminant2: Option<u16>,
    /// As-shot white-balance neutral coordinates (reciprocal gains, green = 1).
    pub as_shot_neutral: [f32; 3],
    /// Optional placeholder for future EXIF fields.
    pub extra_exif: Option<ExtraExif>,
}

/// Active-area-cropped Bayer sensor frame with validated metadata.
#[derive(Debug, Clone)]
pub struct BayerFrame {
    /// Frame dimensions in sensor pixels (strictly even after normalization).
    pub dims: ImageDims,
    /// CFA pattern (always [`CfaPattern::Rggb`] after [`normalize_to_rggb`]).
    pub cfa: CfaPattern,
    /// Row-major 16-bit Bayer samples (`dims.width() * dims.height()`).
    pub samples: Vec<u16>,
    /// Black level per CFA plane in `[R, G1, G2, B]` order after normalization.
    pub black: [u16; 4],
    /// Sensor white level.
    pub white: u16,
    /// Camera and colour metadata.
    pub metadata: RawMetadata,
    /// Whether the source file used Canon C-RAW compression.
    pub is_c_raw: bool,
}

/// Find the matching [`CameraProfile`] for `make` and `model`.
pub fn find_camera_profile(make: &str, model: &str) -> Option<&'static CameraProfile> {
    CAMERA_PROFILES.iter().find(|p| {
        p.make.eq_ignore_ascii_case(make.trim()) && p.model.eq_ignore_ascii_case(model.trim())
    })
}

/// Compute the 0-or-1-pixel shift `(x_off, y_off)` required to align `cfa` to `RGGB`.
pub const fn rggb_shift(cfa: CfaPattern) -> (usize, usize) {
    match cfa {
        CfaPattern::Rggb => (0, 0),
        CfaPattern::Grbg => (1, 0),
        CfaPattern::Gbrg => (0, 1),
        CfaPattern::Bggr => (1, 1),
    }
}

/// Reorder a 2×2 black-level array `[tl, tr, bl, br]` after shifting by `(x_off, y_off)`.
const fn reorder_black(black: [u16; 4], cfa: CfaPattern) -> [u16; 4] {
    match cfa {
        CfaPattern::Rggb => black,
        CfaPattern::Grbg => [black[1], black[0], black[3], black[2]],
        CfaPattern::Gbrg => [black[2], black[3], black[0], black[1]],
        CfaPattern::Bggr => [black[3], black[2], black[1], black[0]],
    }
}

/// Normalize a Bayer frame to [`CfaPattern::Rggb`] using a 0 or 1 px shift
/// and trimming any trailing odd row/column so width and height are strictly even.
///
/// # Errors
///
/// Returns [`RawError::InvalidMetadata`] if the shifted/trimmed dimensions are zero
/// or if `samples.len()` does not match `dims`.
pub fn normalize_to_rggb(
    samples: &[u16],
    dims: ImageDims,
    cfa: CfaPattern,
    black: [u16; 4],
) -> Result<(Vec<u16>, ImageDims, [u16; 4]), RawError> {
    let w = dims.width() as usize;
    let h = dims.height() as usize;
    let expected = w
        .checked_mul(h)
        .ok_or_else(|| RawError::InvalidMetadata("frame dimensions overflow".to_owned()))?;
    if samples.len() != expected {
        return Err(RawError::InvalidMetadata(format!(
            "sample count {} does not match {}x{} ({expected})",
            samples.len(),
            w,
            h
        )));
    }

    let (x_off, y_off) = rggb_shift(cfa);
    let rem_w = w.checked_sub(x_off).ok_or_else(|| {
        RawError::InvalidMetadata("frame width too small for CFA shift".to_owned())
    })?;
    let rem_h = h.checked_sub(y_off).ok_or_else(|| {
        RawError::InvalidMetadata("frame height too small for CFA shift".to_owned())
    })?;
    let out_w = rem_w & !1;
    let out_h = rem_h & !1;
    if out_w == 0 || out_h == 0 {
        return Err(RawError::InvalidMetadata(
            "normalized frame has zero dimension".to_owned(),
        ));
    }

    let out_dims = ImageDims::new(
        u32::try_from(out_w)
            .map_err(|_| RawError::InvalidMetadata("output width exceeds u32".to_owned()))?,
        u32::try_from(out_h)
            .map_err(|_| RawError::InvalidMetadata("output height exceeds u32".to_owned()))?,
    )?;

    let mut out = Vec::with_capacity(out_w * out_h);
    for y in 0..out_h {
        let row_start = (y + y_off) * w + x_off;
        out.extend_from_slice(&samples[row_start..row_start + out_w]);
    }

    Ok((out, out_dims, reorder_black(black, cfa)))
}

fn check_matrix_finite(name: &str, m: &[[f32; 3]; 3]) -> Result<(), RawError> {
    for (r, row) in m.iter().enumerate() {
        for (c, &v) in row.iter().enumerate() {
            if !v.is_finite() {
                return Err(RawError::InvalidMetadata(format!(
                    "{name}[{r}][{c}] is not finite ({v})"
                )));
            }
        }
    }
    Ok(())
}

/// Validate camera support, C-RAW flag, colour metadata, levels, and sample length.
///
/// # Errors
///
/// Returns a typed [`RawError`] describing the first failed check.
pub fn validate_raw_metadata(frame: &BayerFrame) -> Result<(), RawError> {
    if frame.is_c_raw {
        return Err(RawError::CrawNotSupported);
    }

    if find_camera_profile(&frame.metadata.make, &frame.metadata.model).is_none() {
        return Err(RawError::UnsupportedCamera {
            make: frame.metadata.make.clone(),
            model: frame.metadata.model.clone(),
        });
    }

    if frame
        .metadata
        .color_matrix1
        .iter()
        .flatten()
        .all(|&v| v == 0.0)
    {
        return Err(RawError::MissingColorMatrix);
    }

    check_matrix_finite("color_matrix1", &frame.metadata.color_matrix1)?;
    if let Some(m2) = &frame.metadata.color_matrix2 {
        check_matrix_finite("color_matrix2", m2)?;
    }

    for (i, &n) in frame.metadata.as_shot_neutral.iter().enumerate() {
        if !n.is_finite() || n <= 0.0 {
            return Err(RawError::InvalidMetadata(format!(
                "as_shot_neutral[{i}] must be positive and finite (got {n})"
            )));
        }
    }

    for (c, &b) in frame.black.iter().enumerate() {
        if frame.white <= b {
            return Err(RawError::InvalidMetadata(format!(
                "white level ({}) must be greater than black[{c}] ({b})",
                frame.white
            )));
        }
    }

    let expected = usize::try_from(frame.dims.pixel_count())
        .map_err(|_| RawError::InvalidMetadata("pixel count overflows usize".to_owned()))?;
    if frame.samples.len() != expected {
        return Err(RawError::InvalidMetadata(format!(
            "sample count {} does not match {}x{} ({expected})",
            frame.samples.len(),
            frame.dims.width(),
            frame.dims.height()
        )));
    }

    Ok(())
}
