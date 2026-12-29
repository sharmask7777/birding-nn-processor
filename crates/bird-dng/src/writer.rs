//! Little-endian TIFF/EP linear DNG serializer and atomic file writer.

use std::fs::File;
use std::io::Write;
use std::path::Path;

use bird_core::ImageDims;
use bird_raw::RawMetadata;
use sha2::{Digest, Sha256};
use tempfile::NamedTempFile;

use crate::error::DngError;
use crate::tags::{TagEntry, build_ifd_entries_with_layout};

/// In-memory linear 16-bit RGB DNG image ready to be serialized.
#[derive(Debug, Clone, Copy)]
pub struct LinearDng<'a> {
    /// Interleaved RGB 16-bit linear camera samples (`3 * width * height`).
    pub rgb: &'a [u16],
    /// Image dimensions.
    pub dims: ImageDims,
    /// Camera and colour metadata.
    pub metadata: &'a RawMetadata,
    /// Software tag value written into TIFF tag 305.
    pub software: &'a str,
}

fn hex_sha256(digest: &[u8]) -> String {
    let mut s = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut s, "{b:02x}");
    }
    s
}

/// Encode a [`LinearDng`] into a little-endian uncompressed TIFF/EP byte buffer.
///
/// # Errors
///
/// Returns [`DngError::Layout`] if `rgb.len() != 3 * width * height` or if any
/// offset/count overflows `u32`, or [`DngError::Encode`] if metadata is invalid.
pub fn encode_linear_dng(dng: &LinearDng<'_>) -> Result<Vec<u8>, DngError> {
    let expected_samples = dng
        .dims
        .pixel_count()
        .checked_mul(3)
        .ok_or_else(|| DngError::Layout("RGB sample count overflow".to_owned()))?;
    if dng.rgb.len() as u64 != expected_samples {
        return Err(DngError::Layout(format!(
            "expected {expected_samples} u16 samples, got {}",
            dng.rgb.len()
        )));
    }

    let strip_byte_count_u64 = expected_samples
        .checked_mul(2)
        .ok_or_else(|| DngError::Layout("strip byte count overflow".to_owned()))?;
    let strip_byte_count = u32::try_from(strip_byte_count_u64)
        .map_err(|_| DngError::Layout("strip byte count exceeds u32".to_owned()))?;

    // First pass to compute out-of-line data size and strip offset.
    let placeholder_entries =
        build_ifd_entries_with_layout(dng.dims, dng.metadata, dng.software, 0, strip_byte_count)?;

    let ifd_offset: usize = 8;
    let ifd_size = 2 + placeholder_entries.len() * 12 + 4;
    let mut value_area_len: usize = 0;
    for entry in &placeholder_entries {
        let raw_len = entry.value.count() * entry.value.tiff_type().elem_size();
        if raw_len > 4 {
            value_area_len += raw_len + (raw_len % 2);
        }
    }

    let strip_offset_usize = ifd_offset
        .checked_add(ifd_size)
        .and_then(|v| v.checked_add(value_area_len))
        .ok_or_else(|| DngError::Layout("DNG offset overflow".to_owned()))?;
    // Ensure even alignment.
    let strip_offset_usize = strip_offset_usize + (strip_offset_usize % 2);
    let strip_offset = u32::try_from(strip_offset_usize)
        .map_err(|_| DngError::Layout("strip offset exceeds u32".to_owned()))?;

    let entries = build_ifd_entries_with_layout(
        dng.dims,
        dng.metadata,
        dng.software,
        strip_offset,
        strip_byte_count,
    )?;

    let total_size = strip_offset_usize
        .checked_add(strip_byte_count as usize)
        .ok_or_else(|| DngError::Layout("total DNG size overflow".to_owned()))?;
    let mut buf = Vec::with_capacity(total_size);

    // TIFF little-endian header: "II", magic 42, IFD offset 8.
    buf.extend_from_slice(b"II");
    buf.extend_from_slice(&42u16.to_le_bytes());
    buf.extend_from_slice(&8u32.to_le_bytes());

    write_ifd(&mut buf, &entries, ifd_offset + ifd_size)?;

    // Pad to strip_offset (even alignment).
    while buf.len() < strip_offset_usize {
        buf.push(0);
    }

    for &sample in dng.rgb {
        buf.extend_from_slice(&sample.to_le_bytes());
    }

    Ok(buf)
}

fn write_ifd(buf: &mut Vec<u8>, entries: &[TagEntry], data_start: usize) -> Result<(), DngError> {
    let count = u16::try_from(entries.len())
        .map_err(|_| DngError::Encode("too many IFD entries".to_owned()))?;
    buf.extend_from_slice(&count.to_le_bytes());

    let mut data_buf = Vec::new();
    for entry in entries {
        buf.extend_from_slice(&entry.tag.to_le_bytes());
        buf.extend_from_slice(&(entry.value.tiff_type() as u16).to_le_bytes());
        let elem_count = u32::try_from(entry.value.count())
            .map_err(|_| DngError::Encode("IFD value count exceeds u32".to_owned()))?;
        buf.extend_from_slice(&elem_count.to_le_bytes());

        let raw = entry.value.to_le_bytes();
        if raw.len() <= 4 {
            let mut inline = [0u8; 4];
            inline[..raw.len()].copy_from_slice(&raw);
            buf.extend_from_slice(&inline);
        } else {
            let offset = data_start
                .checked_add(data_buf.len())
                .ok_or_else(|| DngError::Layout("IFD value offset overflow".to_owned()))?;
            let offset_u32 = u32::try_from(offset)
                .map_err(|_| DngError::Layout("IFD value offset exceeds u32".to_owned()))?;
            buf.extend_from_slice(&offset_u32.to_le_bytes());
            data_buf.extend_from_slice(&raw);
            if !raw.len().is_multiple_of(2) {
                data_buf.push(0);
            }
        }
    }

    // Next IFD offset = 0 (single IFD).
    buf.extend_from_slice(&0u32.to_le_bytes());
    buf.extend_from_slice(&data_buf);
    Ok(())
}

/// Atomically write a [`LinearDng`] to `path`, returning its lowercase hex SHA-256 digest.
///
/// Uses a temporary file in `path`'s parent directory, calls `sync_all`, persists
/// without clobbering when `!overwrite`, and syncs the parent directory.
///
/// # Errors
///
/// Returns [`DngError::OutputExists`] if `!overwrite` and `path` already exists,
/// [`DngError::Layout`] / [`DngError::Encode`] on invalid input, or [`DngError::Io`] on
/// filesystem errors.
pub fn write_linear_dng_atomic(
    path: &Path,
    dng: &LinearDng<'_>,
    overwrite: bool,
) -> Result<String, DngError> {
    let bytes = encode_linear_dng(dng)?;

    let mut hasher = Sha256::new();
    hasher.update(&bytes);
    let sha = hex_sha256(&hasher.finalize());

    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));

    let mut tmp = NamedTempFile::new_in(parent)?;
    tmp.write_all(&bytes)?;
    tmp.as_file().sync_all()?;

    if overwrite {
        tmp.persist(path).map_err(|e| DngError::Io(e.error))?;
    } else {
        tmp.persist_noclobber(path).map_err(|e| {
            if e.error.kind() == std::io::ErrorKind::AlreadyExists {
                DngError::OutputExists
            } else {
                DngError::Io(e.error)
            }
        })?;
    }

    File::open(parent)?.sync_all()?;
    Ok(sha)
}
