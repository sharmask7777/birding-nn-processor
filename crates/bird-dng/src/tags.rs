//! TIFF/EP and DNG 1.4 IFD tag construction and validation.

use bird_core::ImageDims;
use bird_raw::RawMetadata;

use crate::error::DngError;

/// Fixed denominator used for `ColorMatrix1` and `ColorMatrix2` `SRATIONAL` entries.
pub const COLOR_MATRIX_DENOM: i32 = 10_000;

/// Fixed denominator used for `AsShotNeutral` `RATIONAL` entries.
pub const AS_SHOT_NEUTRAL_DENOM: u32 = 1_000_000;

/// TIFF tag IDs written into the linear DNG IFD.
pub mod tag_id {
    /// `NewSubfileType` (LONG, 0 = full-resolution image).
    pub const NEW_SUBFILE_TYPE: u16 = 254;
    /// `ImageWidth` (LONG).
    pub const IMAGE_WIDTH: u16 = 256;
    /// `ImageLength` (LONG).
    pub const IMAGE_LENGTH: u16 = 257;
    /// `BitsPerSample` (SHORT[3]).
    pub const BITS_PER_SAMPLE: u16 = 258;
    /// `Compression` (SHORT, 1 = uncompressed).
    pub const COMPRESSION: u16 = 259;
    /// `PhotometricInterpretation` (SHORT, 34892 = `LinearRaw`).
    pub const PHOTOMETRIC_INTERPRETATION: u16 = 262;
    /// `Make` (ASCII).
    pub const MAKE: u16 = 271;
    /// `Model` (ASCII).
    pub const MODEL: u16 = 272;
    /// `StripOffsets` (LONG).
    pub const STRIP_OFFSETS: u16 = 273;
    /// `Orientation` (SHORT).
    pub const ORIENTATION: u16 = 274;
    /// `SamplesPerPixel` (SHORT).
    pub const SAMPLES_PER_PIXEL: u16 = 277;
    /// `RowsPerStrip` (LONG).
    pub const ROWS_PER_STRIP: u16 = 278;
    /// `StripByteCounts` (LONG).
    pub const STRIP_BYTE_COUNTS: u16 = 279;
    /// `PlanarConfiguration` (SHORT, 1 = chunky).
    pub const PLANAR_CONFIGURATION: u16 = 284;
    /// `Software` (ASCII).
    pub const SOFTWARE: u16 = 305;
    /// `DateTime` (ASCII, 20 bytes including NUL).
    pub const DATE_TIME: u16 = 306;
    /// `DNGVersion` (BYTE[4]).
    pub const DNG_VERSION: u16 = 50706;
    /// `DNGBackwardVersion` (BYTE[4]).
    pub const DNG_BACKWARD_VERSION: u16 = 50707;
    /// `UniqueCameraModel` (ASCII).
    pub const UNIQUE_CAMERA_MODEL: u16 = 50708;
    /// `BlackLevel` (LONG[3]).
    pub const BLACK_LEVEL: u16 = 50714;
    /// `WhiteLevel` (LONG[3]).
    pub const WHITE_LEVEL: u16 = 50717;
    /// `ColorMatrix1` (SRATIONAL[9]).
    pub const COLOR_MATRIX_1: u16 = 50721;
    /// `ColorMatrix2` (SRATIONAL[9]).
    pub const COLOR_MATRIX_2: u16 = 50722;
    /// `AsShotNeutral` (RATIONAL[3]).
    pub const AS_SHOT_NEUTRAL: u16 = 50728;
    /// `CalibrationIlluminant1` (SHORT).
    pub const CALIBRATION_ILLUMINANT_1: u16 = 50778;
    /// `CalibrationIlluminant2` (SHORT).
    pub const CALIBRATION_ILLUMINANT_2: u16 = 50779;
}

/// TIFF field type codes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u16)]
pub enum TiffType {
    /// 8-bit unsigned integer.
    Byte = 1,
    /// NUL-terminated ASCII string.
    Ascii = 2,
    /// 16-bit unsigned integer.
    Short = 3,
    /// 32-bit unsigned integer.
    Long = 4,
    /// Two 32-bit unsigned integers (numerator, denominator).
    Rational = 5,
    /// Two 32-bit signed integers (numerator, denominator).
    SRational = 10,
}

impl TiffType {
    /// Size in bytes of a single element of this TIFF type.
    pub const fn elem_size(self) -> usize {
        match self {
            Self::Byte | Self::Ascii => 1,
            Self::Short => 2,
            Self::Long => 4,
            Self::Rational | Self::SRational => 8,
        }
    }
}

/// Typed value stored in a TIFF IFD entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TagValue {
    /// `BYTE` array.
    Byte(Vec<u8>),
    /// `ASCII` bytes including trailing NUL terminator.
    Ascii(Vec<u8>),
    /// `SHORT` array.
    Short(Vec<u16>),
    /// `LONG` array.
    Long(Vec<u32>),
    /// `RATIONAL` `(numerator, denominator)` array.
    Rational(Vec<(u32, u32)>),
    /// `SRATIONAL` `(numerator, denominator)` array.
    SRational(Vec<(i32, i32)>),
}

impl TagValue {
    /// TIFF field type code for this value.
    pub const fn tiff_type(&self) -> TiffType {
        match self {
            Self::Byte(_) => TiffType::Byte,
            Self::Ascii(_) => TiffType::Ascii,
            Self::Short(_) => TiffType::Short,
            Self::Long(_) => TiffType::Long,
            Self::Rational(_) => TiffType::Rational,
            Self::SRational(_) => TiffType::SRational,
        }
    }

    /// Number of elements in this value.
    pub const fn count(&self) -> usize {
        match self {
            Self::Byte(v) | Self::Ascii(v) => v.len(),
            Self::Short(v) => v.len(),
            Self::Long(v) => v.len(),
            Self::Rational(v) => v.len(),
            Self::SRational(v) => v.len(),
        }
    }

    /// Serialized little-endian byte representation of this value.
    pub fn to_le_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.count() * self.tiff_type().elem_size());
        match self {
            Self::Byte(v) | Self::Ascii(v) => out.extend_from_slice(v),
            Self::Short(v) => {
                for &x in v {
                    out.extend_from_slice(&x.to_le_bytes());
                }
            }
            Self::Long(v) => {
                for &x in v {
                    out.extend_from_slice(&x.to_le_bytes());
                }
            }
            Self::Rational(v) => {
                for &(n, d) in v {
                    out.extend_from_slice(&n.to_le_bytes());
                    out.extend_from_slice(&d.to_le_bytes());
                }
            }
            Self::SRational(v) => {
                for &(n, d) in v {
                    out.extend_from_slice(&n.to_le_bytes());
                    out.extend_from_slice(&d.to_le_bytes());
                }
            }
        }
        out
    }
}

/// Single IFD entry pairing a numeric tag ID with its typed value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TagEntry {
    /// Numeric TIFF/DNG tag identifier.
    pub tag: u16,
    /// Typed value for this tag.
    pub value: TagValue,
}

fn ascii_nul(s: &str) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(s.len() + 1);
    bytes.extend_from_slice(s.as_bytes());
    bytes.push(0);
    bytes
}

fn f32_to_srational(val: f32, name: &str) -> Result<(i32, i32), DngError> {
    if !val.is_finite() {
        return Err(DngError::Encode(format!(
            "{name} contains non-finite value"
        )));
    }
    let scaled = (f64::from(val) * f64::from(COLOR_MATRIX_DENOM)).round();
    if !scaled.is_finite() || scaled < f64::from(i32::MIN) || scaled > f64::from(i32::MAX) {
        return Err(DngError::Encode(format!(
            "{name} value {val} overflows i32 SRATIONAL numerator"
        )));
    }
    #[allow(clippy::cast_possible_truncation)]
    Ok((scaled as i32, COLOR_MATRIX_DENOM))
}

fn f32_to_positive_rational(val: f32, name: &str) -> Result<(u32, u32), DngError> {
    if !val.is_finite() || val <= 0.0 {
        return Err(DngError::Encode(format!(
            "{name} must be finite and positive, got {val}"
        )));
    }
    let scaled = (f64::from(val) * f64::from(AS_SHOT_NEUTRAL_DENOM)).round();
    if !scaled.is_finite() || scaled <= 0.0 || scaled > f64::from(u32::MAX) {
        return Err(DngError::Encode(format!(
            "{name} value {val} overflows u32 RATIONAL numerator"
        )));
    }
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    Ok((scaled as u32, AS_SHOT_NEUTRAL_DENOM))
}

fn encode_color_matrix(matrix: &[[f32; 3]; 3], name: &str) -> Result<TagValue, DngError> {
    let mut entries = Vec::with_capacity(9);
    for row in matrix {
        for &val in row {
            entries.push(f32_to_srational(val, name)?);
        }
    }
    Ok(TagValue::SRational(entries))
}

fn encode_as_shot_neutral(neutral: [f32; 3]) -> Result<TagValue, DngError> {
    let mut entries = Vec::with_capacity(3);
    for val in neutral {
        entries.push(f32_to_positive_rational(val, "AsShotNeutral")?);
    }
    Ok(TagValue::Rational(entries))
}

fn encode_datetime(dt: &str) -> Result<TagValue, DngError> {
    if dt.len() != 19 || !dt.is_ascii() {
        return Err(DngError::Encode(format!(
            "DateTime must be 19 ASCII characters (YYYY:MM:DD HH:MM:SS), got {dt:?}"
        )));
    }
    Ok(TagValue::Ascii(ascii_nul(dt)))
}

/// Build the full list of linear DNG IFD entries sorted strictly ascending by tag ID.
///
/// Uses default `software = "birdproc"`, `strip_offset = 0`, and `strip_byte_count`
/// computed from `dims`.
///
/// # Errors
///
/// Returns [`DngError::Layout`] if the image byte count overflows `u32`, or
/// [`DngError::Encode`] if any colour metadata or timestamp field is invalid.
pub fn build_ifd_entries(
    dims: ImageDims,
    metadata: &RawMetadata,
) -> Result<Vec<TagEntry>, DngError> {
    let byte_count_u64 = dims
        .pixel_count()
        .checked_mul(6)
        .ok_or_else(|| DngError::Layout("strip byte count overflow".to_owned()))?;
    let byte_count = u32::try_from(byte_count_u64)
        .map_err(|_| DngError::Layout("strip byte count exceeds u32".to_owned()))?;
    build_ifd_entries_with_layout(dims, metadata, "birdproc", 0, byte_count)
}

/// Build IFD entries with explicit `software`, `strip_offset`, and `strip_byte_count`.
///
/// Entries are guaranteed to be sorted strictly ascending by numeric tag ID with no duplicates.
///
/// # Errors
///
/// Returns [`DngError::Encode`] if any colour metadata or timestamp field is invalid.
#[allow(clippy::too_many_lines)]
pub(crate) fn build_ifd_entries_with_layout(
    dims: ImageDims,
    metadata: &RawMetadata,
    software: &str,
    strip_offset: u32,
    strip_byte_count: u32,
) -> Result<Vec<TagEntry>, DngError> {
    let color_matrix1 = encode_color_matrix(&metadata.color_matrix1, "ColorMatrix1")?;
    let color_matrix2 = metadata
        .color_matrix2
        .as_ref()
        .map(|m| encode_color_matrix(m, "ColorMatrix2"))
        .transpose()?;
    let as_shot_neutral = encode_as_shot_neutral(metadata.as_shot_neutral)?;
    let datetime = metadata
        .datetime
        .as_deref()
        .map(encode_datetime)
        .transpose()?;

    let mut entries = vec![
        TagEntry {
            tag: tag_id::NEW_SUBFILE_TYPE,
            value: TagValue::Long(vec![0]),
        },
        TagEntry {
            tag: tag_id::IMAGE_WIDTH,
            value: TagValue::Long(vec![dims.width()]),
        },
        TagEntry {
            tag: tag_id::IMAGE_LENGTH,
            value: TagValue::Long(vec![dims.height()]),
        },
        TagEntry {
            tag: tag_id::BITS_PER_SAMPLE,
            value: TagValue::Short(vec![16, 16, 16]),
        },
        TagEntry {
            tag: tag_id::COMPRESSION,
            value: TagValue::Short(vec![1]),
        },
        TagEntry {
            tag: tag_id::PHOTOMETRIC_INTERPRETATION,
            value: TagValue::Short(vec![34892]),
        },
        TagEntry {
            tag: tag_id::MAKE,
            value: TagValue::Ascii(ascii_nul(&metadata.make)),
        },
        TagEntry {
            tag: tag_id::MODEL,
            value: TagValue::Ascii(ascii_nul(&metadata.model)),
        },
        TagEntry {
            tag: tag_id::STRIP_OFFSETS,
            value: TagValue::Long(vec![strip_offset]),
        },
        TagEntry {
            tag: tag_id::ORIENTATION,
            value: TagValue::Short(vec![metadata.orientation]),
        },
        TagEntry {
            tag: tag_id::SAMPLES_PER_PIXEL,
            value: TagValue::Short(vec![3]),
        },
        TagEntry {
            tag: tag_id::ROWS_PER_STRIP,
            value: TagValue::Long(vec![dims.height()]),
        },
        TagEntry {
            tag: tag_id::STRIP_BYTE_COUNTS,
            value: TagValue::Long(vec![strip_byte_count]),
        },
        TagEntry {
            tag: tag_id::PLANAR_CONFIGURATION,
            value: TagValue::Short(vec![1]),
        },
        TagEntry {
            tag: tag_id::SOFTWARE,
            value: TagValue::Ascii(ascii_nul(software)),
        },
    ];

    if let Some(dt) = datetime {
        entries.push(TagEntry {
            tag: tag_id::DATE_TIME,
            value: dt,
        });
    }

    entries.extend([
        TagEntry {
            tag: tag_id::DNG_VERSION,
            value: TagValue::Byte(vec![1, 4, 0, 0]),
        },
        TagEntry {
            tag: tag_id::DNG_BACKWARD_VERSION,
            value: TagValue::Byte(vec![1, 1, 0, 0]),
        },
        TagEntry {
            tag: tag_id::UNIQUE_CAMERA_MODEL,
            value: TagValue::Ascii(ascii_nul(&metadata.unique_camera_model)),
        },
        TagEntry {
            tag: tag_id::BLACK_LEVEL,
            value: TagValue::Long(vec![0, 0, 0]),
        },
        TagEntry {
            tag: tag_id::WHITE_LEVEL,
            value: TagValue::Long(vec![65535, 65535, 65535]),
        },
        TagEntry {
            tag: tag_id::COLOR_MATRIX_1,
            value: color_matrix1,
        },
    ]);

    if let Some(cm2) = color_matrix2 {
        entries.push(TagEntry {
            tag: tag_id::COLOR_MATRIX_2,
            value: cm2,
        });
    }

    entries.push(TagEntry {
        tag: tag_id::AS_SHOT_NEUTRAL,
        value: as_shot_neutral,
    });
    entries.push(TagEntry {
        tag: tag_id::CALIBRATION_ILLUMINANT_1,
        value: TagValue::Short(vec![metadata.illuminant1]),
    });

    if let Some(ill2) = metadata.illuminant2 {
        entries.push(TagEntry {
            tag: tag_id::CALIBRATION_ILLUMINANT_2,
            value: TagValue::Short(vec![ill2]),
        });
    }

    // Verify strictly ascending tag IDs (no duplicates).
    for pair in entries.windows(2) {
        if pair[0].tag >= pair[1].tag {
            return Err(DngError::Encode(format!(
                "IFD tags not strictly ascending: {} followed by {}",
                pair[0].tag, pair[1].tag
            )));
        }
    }

    Ok(entries)
}
