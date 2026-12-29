//! CR3 decoding via `rawler`.

use std::fs::File;
use std::io::Read;
use std::path::Path;

use bird_core::ImageDims;
use rawler::RawImageData;
use rawler::imgop::Rect;
use rawler::rawsource::RawSource;
use sha2::{Digest, Sha256};

use crate::bayer::{
    BayerFrame, CfaPattern, RawMetadata, find_camera_profile, normalize_to_rggb,
    validate_raw_metadata,
};
use crate::error::RawError;

fn read_and_hash(path: &Path) -> Result<(Vec<u8>, String), RawError> {
    let mut file = File::open(path)?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;
    let mut hasher = Sha256::new();
    hasher.update(&bytes);
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write as _;
        let _ = write!(hex, "{b:02x}");
    }
    Ok((bytes, hex))
}

fn cfa_from_pattern_string(name: &str) -> Result<CfaPattern, RawError> {
    match name.to_ascii_uppercase().as_str() {
        "RGGB" => Ok(CfaPattern::Rggb),
        "BGGR" => Ok(CfaPattern::Bggr),
        "GRBG" => Ok(CfaPattern::Grbg),
        "GBRG" => Ok(CfaPattern::Gbrg),
        other => Err(RawError::InvalidMetadata(format!(
            "unsupported CFA pattern: {other}"
        ))),
    }
}

fn extract_u16_samples(data: &RawImageData) -> Result<Vec<u16>, RawError> {
    match data {
        RawImageData::Integer(v) => Ok(v.clone()),
        RawImageData::Float(_) => Err(RawError::InvalidMetadata(
            "expected integer Bayer samples, got float".to_owned(),
        )),
    }
}

fn crop_rect(
    samples: &[u16],
    width: usize,
    height: usize,
    rect: Rect,
) -> Result<(Vec<u16>, ImageDims), RawError> {
    let x0 = rect.p.x;
    let y0 = rect.p.y;
    let cw = rect.d.w;
    let ch = rect.d.h;
    if x0 + cw > width || y0 + ch > height || cw == 0 || ch == 0 {
        return Err(RawError::InvalidMetadata(format!(
            "active area {x0},{y0} {cw}x{ch} out of bounds for {width}x{height}"
        )));
    }
    let mut out = Vec::with_capacity(cw * ch);
    for y in 0..ch {
        let start = (y0 + y) * width + x0;
        out.extend_from_slice(&samples[start..start + cw]);
    }
    let dims = ImageDims::new(
        u32::try_from(cw)
            .map_err(|_| RawError::InvalidMetadata("crop width exceeds u32".to_owned()))?,
        u32::try_from(ch)
            .map_err(|_| RawError::InvalidMetadata("crop height exceeds u32".to_owned()))?,
    )?;
    Ok((out, dims))
}

type ColorMatrix3 = [[f32; 3]; 3];

fn extract_color_matrix(
    raw: &rawler::RawImage,
) -> Result<(ColorMatrix3, Option<ColorMatrix3>), RawError> {
    let m1 = raw
        .color_matrix
        .get(&rawler::imgop::xyz::Illuminant::D65)
        .or_else(|| raw.color_matrix.values().next());
    let Some(m1) = m1 else {
        return Err(RawError::MissingColorMatrix);
    };
    let to_3x3 = |slice: &[f32]| -> Result<[[f32; 3]; 3], RawError> {
        if slice.len() < 9 {
            return Err(RawError::InvalidMetadata(format!(
                "color matrix has {} elements, expected at least 9",
                slice.len()
            )));
        }
        Ok([
            [slice[0], slice[1], slice[2]],
            [slice[3], slice[4], slice[5]],
            [slice[6], slice[7], slice[8]],
        ])
    };
    let cm1 = to_3x3(m1)?;
    let cm2 = raw
        .color_matrix
        .get(&rawler::imgop::xyz::Illuminant::A)
        .map(|v| to_3x3(v))
        .transpose()?;
    Ok((cm1, cm2))
}

fn as_shot_neutral_from_wb(wb_coeffs: [f32; 4]) -> Result<[f32; 3], RawError> {
    let r = wb_coeffs[0];
    let g = f32::midpoint(
        wb_coeffs[1],
        if wb_coeffs[3] > 0.0 {
            wb_coeffs[3]
        } else {
            wb_coeffs[1]
        },
    );
    let b = wb_coeffs[2];
    if !r.is_finite() || !g.is_finite() || !b.is_finite() || r <= 0.0 || g <= 0.0 || b <= 0.0 {
        return Err(RawError::InvalidMetadata(format!(
            "invalid white-balance coefficients: {wb_coeffs:?}"
        )));
    }
    // Reciprocal camera gains normalized so green = 1.0.
    Ok([g / r, 1.0, g / b])
}

/// Decode a supported RAW file into an active-area-cropped, RGGB-aligned [`BayerFrame`].
///
/// Returns `(frame, input_sha256)`.
///
/// # Errors
///
/// Returns [`RawError`] if the file format or camera is unsupported, if the file is
/// C-RAW, if decoding fails, or if required metadata is missing/invalid.
pub fn decode_supported_raw(path: &Path) -> Result<(BayerFrame, String), RawError> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .ok_or(RawError::UnsupportedFormat)?;
    if ext != "cr3" {
        return Err(RawError::UnsupportedFormat);
    }

    let (bytes, sha256) = read_and_hash(path)?;
    let rawsource = RawSource::new_from_slice(&bytes);
    let decoder = rawler::get_decoder(&rawsource).map_err(|e| RawError::Decode(e.to_string()))?;
    let params = rawler::decoders::RawDecodeParams::default();
    let raw = decoder
        .raw_image(&rawsource, &params, false)
        .map_err(|e| RawError::Decode(e.to_string()))?;

    let make = raw.make.clone();
    let model = raw.model.clone();
    if find_camera_profile(&make, &model).is_none() {
        return Err(RawError::UnsupportedCamera { make, model });
    }

    let raw_samples = extract_u16_samples(&raw.data)?;
    let (cropped_samples, cropped_dims) = if let Some(area) = raw.active_area {
        crop_rect(&raw_samples, raw.width, raw.height, area)?
    } else {
        let dims = ImageDims::new(
            u32::try_from(raw.width)
                .map_err(|_| RawError::InvalidMetadata("width exceeds u32".to_owned()))?,
            u32::try_from(raw.height)
                .map_err(|_| RawError::InvalidMetadata("height exceeds u32".to_owned()))?,
        )?;
        (raw_samples, dims)
    };

    let cfa_name = raw.camera.cfa.name.clone();
    let cfa = cfa_from_pattern_string(&cfa_name)?;
    let black_u16 = |idx: usize| -> Result<u16, RawError> {
        let Some(val) = raw.blacklevel.levels.get(idx) else {
            return Ok(0);
        };
        let f = val.as_f32();
        if !f.is_finite() || f < 0.0 || f > f32::from(u16::MAX) {
            return Err(RawError::InvalidMetadata(format!(
                "black[{idx}] out of u16 range: {f}"
            )));
        }
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        Ok(f.round() as u16)
    };
    let black = [black_u16(0)?, black_u16(1)?, black_u16(2)?, black_u16(3)?];
    let white = u16::try_from(raw.whitelevel.0.first().copied().unwrap_or(0))
        .map_err(|_| RawError::InvalidMetadata("white level exceeds u16".to_owned()))?;

    let (samples, dims, rggb_black) =
        normalize_to_rggb(&cropped_samples, cropped_dims, cfa, black)?;
    let (color_matrix1, color_matrix2) = extract_color_matrix(&raw)?;
    let as_shot_neutral = as_shot_neutral_from_wb(raw.wb_coeffs)?;

    let metadata = RawMetadata {
        unique_camera_model: raw.clean_model.clone(),
        make,
        model,
        orientation: raw.orientation.to_u16(),
        datetime: None,
        color_matrix1,
        color_matrix2,
        illuminant1: 21,                        // D65
        illuminant2: color_matrix2.map(|_| 17), // Standard Light A
        as_shot_neutral,
        extra_exif: None,
    };

    let frame = BayerFrame {
        dims,
        cfa: CfaPattern::Rggb,
        samples,
        black: rggb_black,
        white,
        metadata,
        is_c_raw: false,
    };
    validate_raw_metadata(&frame)?;
    Ok((frame, sha256))
}
