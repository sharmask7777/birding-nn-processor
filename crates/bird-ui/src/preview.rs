//! Background BGRA preview decoding and mtime-invalidated LRU cache.

use std::collections::{HashMap, VecDeque};
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use bird_io::{IoLimits, read_tiff_rgb16_unhashed};
use image::imageops::{FilterType, resize};
use image::{Frame, ImageFormat, RgbaImage};

/// Default maximum edge length (in pixels) for UI preview textures.
pub const DEFAULT_PREVIEW_MAX_EDGE: u32 = 2048;

/// Default maximum number of cached previews.
pub const DEFAULT_PREVIEW_CACHE_CAP: usize = 8;

/// Maximum pixel count allowed when decoding a preview TIFF.
pub const PREVIEW_MAX_DECODE_PIXELS: u64 = 100_000_000;

/// Maximum byte budget scanned when extracting an embedded JPEG preview from a `.CR3` file.
const CR3_SCAN_BUDGET_BYTES: u64 = 64 * 1024 * 1024;

/// Minimum plausible size for an embedded JPEG preview.
const MIN_EMBEDDED_JPEG_BYTES: usize = 64;

/// TIFF `PhotometricInterpretation` value for `LinearRaw` DNG files.
const LINEAR_RAW_PHOTOMETRIC: u16 = 34_892;

/// Decoded preview image with pixels pre-swizzled from RGBA to BGRA for GPUI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreviewImage {
    /// Preview width in pixels.
    pub width: u32,
    /// Preview height in pixels.
    pub height: u32,
    /// Interleaved BGRA pixel buffer with length `width * height * 4`.
    pub bgra: Vec<u8>,
}

impl PreviewImage {
    /// Wraps this pre-swizzled BGRA buffer into a [`gpui::RenderImage`].
    pub fn into_render_image(self) -> Option<gpui::RenderImage> {
        let img = RgbaImage::from_raw(self.width, self.height, self.bgra)?;
        Some(gpui::RenderImage::new(vec![Frame::new(img)]))
    }
}

/// Current state of a cached preview entry.
#[derive(Clone)]
pub enum PreviewState {
    /// Decode is running off the UI thread.
    Loading,
    /// Decoded BGRA texture ready to render via `gpui::img`.
    Ready(Arc<gpui::RenderImage>),
    /// Decoding failed with a user-readable message.
    Failed(String),
    /// RAW or linear DNG path that should be inspected in darktable instead.
    UnsupportedRawCard {
        /// Base filename for display.
        filename: String,
        /// Short explanation instructing the user to open in darktable.
        note: String,
    },
}

/// Cached preview state tagged with the file's modification time.
#[derive(Clone)]
pub struct PreviewEntry {
    /// Modification time observed when this entry was populated.
    pub mtime: SystemTime,
    /// Current preview state.
    pub state: PreviewState,
}

/// Bounded LRU cache of preview entries invalidated on `mtime` changes.
pub struct PreviewCache {
    entries: HashMap<PathBuf, PreviewEntry>,
    order: VecDeque<PathBuf>,
    max_entries: usize,
}

impl PreviewCache {
    /// Creates a new cache holding at most `max_entries` items.
    pub fn new(max_entries: usize) -> Self {
        Self {
            entries: HashMap::new(),
            order: VecDeque::new(),
            max_entries: max_entries.max(1),
        }
    }

    /// Returns the cached state if present and its `mtime` matches `current_mtime`.
    ///
    /// If the stored `mtime` differs, the stale entry is evicted and `None` is returned.
    pub fn get(&mut self, path: &Path, current_mtime: SystemTime) -> Option<&PreviewState> {
        let matches = self
            .entries
            .get(path)
            .is_some_and(|e| e.mtime == current_mtime);
        if !matches {
            self.entries.remove(path);
            self.order.retain(|p| p != path);
            return None;
        }
        self.touch(path);
        self.entries.get(path).map(|e| &e.state)
    }

    /// Returns the cached state without mutating LRU order.
    pub fn peek(&self, path: &Path) -> Option<&PreviewState> {
        self.entries.get(path).map(|e| &e.state)
    }

    /// Inserts or replaces an entry, evicting the least-recently-used item when full.
    pub fn insert(&mut self, path: PathBuf, mtime: SystemTime, state: PreviewState) {
        self.touch(&path);
        self.entries.insert(path, PreviewEntry { mtime, state });
        while self.entries.len() > self.max_entries {
            if let Some(oldest) = self.order.pop_front() {
                self.entries.remove(&oldest);
            } else {
                break;
            }
        }
    }

    /// Returns the number of cached entries.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Returns `true` if the cache is empty.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    fn touch(&mut self, path: &Path) {
        self.order.retain(|p| p != path);
        self.order.push_back(path.to_path_buf());
    }
}

impl Default for PreviewCache {
    fn default() -> Self {
        Self::new(DEFAULT_PREVIEW_CACHE_CAP)
    }
}

/// Returns `true` for `.cr3` and `.linear.dng` paths (case-insensitive).
pub fn is_unsupported_raw(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    let lower = name.to_ascii_lowercase();
    Path::new(&lower)
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("cr3"))
        || lower.ends_with(".linear.dng")
}

/// Builds an [`PreviewState::UnsupportedRawCard`] for RAW/linear DNG files.
pub fn unsupported_raw_card(path: &Path) -> PreviewState {
    let filename = path.file_name().map_or_else(
        || "RAW file".to_owned(),
        |n| n.to_string_lossy().into_owned(),
    );
    PreviewState::UnsupportedRawCard {
        filename,
        note: "RAW/linear DNG preview is not decoded here — open in darktable to inspect."
            .to_owned(),
    }
}

fn is_cr3_path(path: &Path) -> bool {
    path.extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("cr3"))
}

fn is_linear_dng_path(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    let lower = name.to_ascii_lowercase();
    lower.ends_with(".linear.dng")
        || path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("dng"))
}

/// Loads and downscales a preview image off the UI thread, swizzling RGBA to BGRA.
///
/// # Errors
///
/// Returns a user-readable error string if the file cannot be read, decoded, or has an
/// unsupported format.
pub fn load_preview(path: &Path, max_edge: u32) -> Result<PreviewImage, String> {
    if max_edge == 0 {
        return Err("preview max_edge must be greater than 0".to_owned());
    }

    let rgba = if is_cr3_path(path) {
        decode_cr3_rgba8(path)?
    } else if is_linear_dng_path(path) {
        decode_linear_raw_rgba8(path)?
    } else {
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map_or_default(str::to_ascii_lowercase);
        match ext.as_str() {
            "tif" | "tiff" => decode_tiff_rgba8(path).or_else(|_| decode_linear_raw_rgba8(path))?,
            "png" | "jpg" | "jpeg" => decode_image_rgba8(path)?,
            other => return Err(format!("unsupported preview format '.{other}'")),
        }
    };

    let (w, h) = rgba.dimensions();
    let resized = if w.max(h) > max_edge {
        let (nw, nh) = fit_within(w, h, max_edge);
        resize(&rgba, nw, nh, FilterType::Triangle)
    } else {
        rgba
    };

    let (width, height) = resized.dimensions();
    let mut bgra = resized.into_raw();
    for px in bgra.as_chunks_mut::<4>().0 {
        px.swap(0, 2);
    }

    Ok(PreviewImage {
        width,
        height,
        bgra,
    })
}

/// Resolves a preview path into a [`PreviewState`], falling back to `UnsupportedRawCard`
/// for `.CR3` and `.linear.dng` when embedded preview extraction or `LinearRaw` decoding fails.
pub fn load_preview_state(path: &Path, max_edge: u32) -> PreviewState {
    match load_preview(path, max_edge) {
        Ok(preview) => preview.into_render_image().map_or_else(
            || PreviewState::Failed("failed to construct preview RenderImage".to_owned()),
            |render| PreviewState::Ready(Arc::new(render)),
        ),
        Err(msg) => {
            if is_unsupported_raw(path) {
                unsupported_raw_card(path)
            } else {
                PreviewState::Failed(msg)
            }
        }
    }
}

/// Scans up to [`CR3_SCAN_BUDGET_BYTES`] of a `.CR3` file for the largest valid
/// embedded JPEG (`FF D8 ... FF D9`) and decodes it to RGBA8.
fn decode_cr3_rgba8(path: &Path) -> Result<RgbaImage, String> {
    let file = File::open(path).map_err(|e| format!("failed to open CR3 file: {e}"))?;
    let mut buf = Vec::new();
    file.take(CR3_SCAN_BUDGET_BYTES)
        .read_to_end(&mut buf)
        .map_err(|e| format!("failed to read CR3 file: {e}"))?;

    extract_largest_jpeg_rgba8(&buf)
        .ok_or_else(|| "no valid embedded JPEG preview found in CR3 file".to_owned())
}

fn extract_largest_jpeg_rgba8(buf: &[u8]) -> Option<RgbaImage> {
    let mut candidates: Vec<(usize, usize, usize)> = Vec::new();
    let mut i = 0usize;
    while i + 2 < buf.len() {
        if buf[i] == 0xFF && buf[i + 1] == 0xD8 && buf[i + 2] == 0xFF {
            let start = i;
            let mut j = start + 3;
            while j + 1 < buf.len() {
                if buf[j] == 0xFF && buf[j + 1] == 0xD9 {
                    let end = j + 2;
                    let len = end - start;
                    if len >= MIN_EMBEDDED_JPEG_BYTES {
                        candidates.push((len, start, end));
                    }
                    break;
                }
                j += 1;
            }
            i = start + 2;
        } else {
            i += 1;
        }
    }

    candidates.sort_by_key(|c| std::cmp::Reverse(c.0));
    for (_len, start, end) in candidates {
        if let Ok(img) = image::load_from_memory_with_format(&buf[start..end], ImageFormat::Jpeg) {
            return Some(img.to_rgba8());
        }
    }
    None
}

/// Decodes an uncompressed 16-bit RGB `LinearRaw` (`PhotometricInterpretation = 34892`)
/// TIFF/DNG file for preview display, applying a linear-to-sRGB curve without modifying the file.
fn decode_linear_raw_rgba8(path: &Path) -> Result<RgbaImage, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("failed to read linear DNG: {e}"))?;
    decode_linear_raw_bytes(&bytes)
}

#[derive(Default)]
struct LinearRawIfd {
    width: Option<u32>,
    height: Option<u32>,
    bits_per_sample: Option<Vec<u32>>,
    compression: u32,
    photometric: Option<u16>,
    strip_offsets: Option<Vec<u32>>,
    strip_byte_counts: Option<Vec<u32>>,
    samples_per_pixel: u32,
    planar_config: u32,
}

fn read_tiff_u16(bytes: &[u8], offset: usize, little_endian: bool) -> Option<u16> {
    let slice = bytes.get(offset..offset + 2)?;
    let arr: [u8; 2] = slice.try_into().ok()?;
    Some(if little_endian {
        u16::from_le_bytes(arr)
    } else {
        u16::from_be_bytes(arr)
    })
}

fn read_tiff_u32(bytes: &[u8], offset: usize, little_endian: bool) -> Option<u32> {
    let slice = bytes.get(offset..offset + 4)?;
    let arr: [u8; 4] = slice.try_into().ok()?;
    Some(if little_endian {
        u32::from_le_bytes(arr)
    } else {
        u32::from_be_bytes(arr)
    })
}

fn read_tag_values_u32(bytes: &[u8], tag_offset: usize, little_endian: bool) -> Option<Vec<u32>> {
    let field_type = read_tiff_u16(bytes, tag_offset + 2, little_endian)?;
    let count = usize::try_from(read_tiff_u32(bytes, tag_offset + 4, little_endian)?).ok()?;
    let elem_size = match field_type {
        3 => 2usize, // SHORT
        4 => 4usize, // LONG
        _ => return None,
    };
    let total = count.checked_mul(elem_size)?;
    let data_offset = if total <= 4 {
        tag_offset + 8
    } else {
        usize::try_from(read_tiff_u32(bytes, tag_offset + 8, little_endian)?).ok()?
    };
    let mut out = Vec::with_capacity(count);
    for idx in 0..count {
        let pos = data_offset.checked_add(idx.checked_mul(elem_size)?)?;
        let val = if field_type == 3 {
            u32::from(read_tiff_u16(bytes, pos, little_endian)?)
        } else {
            read_tiff_u32(bytes, pos, little_endian)?
        };
        out.push(val);
    }
    Some(out)
}

fn parse_linear_raw_ifd(
    bytes: &[u8],
    ifd_offset: usize,
    little_endian: bool,
) -> Result<LinearRawIfd, String> {
    let entry_count = usize::from(
        read_tiff_u16(bytes, ifd_offset, little_endian)
            .ok_or_else(|| "truncated IFD0 entry count".to_owned())?,
    );
    let mut ifd = LinearRawIfd {
        compression: 1,
        samples_per_pixel: 3,
        planar_config: 1,
        ..LinearRawIfd::default()
    };

    for idx in 0..entry_count {
        let entry_off = ifd_offset + 2 + idx * 12;
        let Some(tag) = read_tiff_u16(bytes, entry_off, little_endian) else {
            return Err("truncated IFD0 entry".to_owned());
        };
        match tag {
            256 => {
                ifd.width = read_tag_values_u32(bytes, entry_off, little_endian)
                    .and_then(|v| v.first().copied());
            }
            257 => {
                ifd.height = read_tag_values_u32(bytes, entry_off, little_endian)
                    .and_then(|v| v.first().copied());
            }
            258 => ifd.bits_per_sample = read_tag_values_u32(bytes, entry_off, little_endian),
            259 => {
                if let Some(val) = read_tag_values_u32(bytes, entry_off, little_endian)
                    .and_then(|v| v.first().copied())
                {
                    ifd.compression = val;
                }
            }
            262 => {
                ifd.photometric = read_tag_values_u32(bytes, entry_off, little_endian)
                    .and_then(|v| v.first().copied())
                    .and_then(|v| u16::try_from(v).ok());
            }
            273 => ifd.strip_offsets = read_tag_values_u32(bytes, entry_off, little_endian),
            277 => {
                if let Some(val) = read_tag_values_u32(bytes, entry_off, little_endian)
                    .and_then(|v| v.first().copied())
                {
                    ifd.samples_per_pixel = val;
                }
            }
            279 => ifd.strip_byte_counts = read_tag_values_u32(bytes, entry_off, little_endian),
            284 => {
                if let Some(val) = read_tag_values_u32(bytes, entry_off, little_endian)
                    .and_then(|v| v.first().copied())
                {
                    ifd.planar_config = val;
                }
            }
            _ => {}
        }
    }
    Ok(ifd)
}

fn decode_linear_raw_bytes(bytes: &[u8]) -> Result<RgbaImage, String> {
    if bytes.len() < 8 {
        return Err("TIFF header too short".to_owned());
    }
    let little_endian = match &bytes[0..2] {
        b"II" => true,
        b"MM" => false,
        _ => return Err("invalid TIFF byte-order mark".to_owned()),
    };
    if read_tiff_u16(bytes, 2, little_endian) != Some(42) {
        return Err("unsupported TIFF magic number".to_owned());
    }
    let ifd_offset = usize::try_from(
        read_tiff_u32(bytes, 4, little_endian).ok_or_else(|| "missing IFD0 offset".to_owned())?,
    )
    .map_err(|_| "IFD0 offset overflow".to_owned())?;
    let ifd = parse_linear_raw_ifd(bytes, ifd_offset, little_endian)?;

    if ifd.photometric != Some(LINEAR_RAW_PHOTOMETRIC) {
        return Err("TIFF is not LinearRaw (PhotometricInterpretation != 34892)".to_owned());
    }
    if ifd.compression != 1 {
        return Err("compressed LinearRaw DNG preview is not supported".to_owned());
    }
    if ifd.samples_per_pixel != 3 || ifd.planar_config != 1 {
        return Err("only chunky 3-channel LinearRaw DNG preview is supported".to_owned());
    }
    let bps = ifd
        .bits_per_sample
        .ok_or_else(|| "missing BitsPerSample tag".to_owned())?;
    if bps.len() != 3 || !bps.iter().all(|&b| b == 16) {
        return Err("only 16-bit RGB LinearRaw DNG preview is supported".to_owned());
    }

    let img_w = ifd
        .width
        .ok_or_else(|| "missing ImageWidth tag".to_owned())?;
    let img_h = ifd
        .height
        .ok_or_else(|| "missing ImageLength tag".to_owned())?;
    let pixel_count_u64 = u64::from(img_w).saturating_mul(u64::from(img_h));
    if pixel_count_u64 == 0 || pixel_count_u64 > PREVIEW_MAX_DECODE_PIXELS {
        return Err("LinearRaw DNG dimensions out of allowed range".to_owned());
    }
    let expected_bytes = usize::try_from(pixel_count_u64.saturating_mul(6))
        .map_err(|_| "LinearRaw DNG buffer size overflow".to_owned())?;

    let offsets = ifd
        .strip_offsets
        .ok_or_else(|| "missing StripOffsets tag".to_owned())?;
    let counts = ifd
        .strip_byte_counts
        .ok_or_else(|| "missing StripByteCounts tag".to_owned())?;
    if offsets.len() != counts.len() {
        return Err("StripOffsets and StripByteCounts length mismatch".to_owned());
    }

    let mut raw = Vec::with_capacity(expected_bytes);
    for (off, cnt) in offsets.into_iter().zip(counts) {
        let start = usize::try_from(off).map_err(|_| "strip offset overflow".to_owned())?;
        let len = usize::try_from(cnt).map_err(|_| "strip length overflow".to_owned())?;
        let end = start
            .checked_add(len)
            .ok_or_else(|| "strip range overflow".to_owned())?;
        let slice = bytes
            .get(start..end)
            .ok_or_else(|| "strip extends past end of file".to_owned())?;
        raw.extend_from_slice(slice);
        if raw.len() >= expected_bytes {
            break;
        }
    }
    if raw.len() < expected_bytes {
        return Err("LinearRaw DNG strip data is shorter than expected".to_owned());
    }

    let pixel_count = usize::try_from(pixel_count_u64)
        .map_err(|_| "LinearRaw DNG pixel count overflow".to_owned())?;
    let mut rgba = Vec::with_capacity(pixel_count.saturating_mul(4));
    for chunk in raw[..expected_bytes].as_chunks::<6>().0 {
        let red = if little_endian {
            u16::from_le_bytes([chunk[0], chunk[1]])
        } else {
            u16::from_be_bytes([chunk[0], chunk[1]])
        };
        let green = if little_endian {
            u16::from_le_bytes([chunk[2], chunk[3]])
        } else {
            u16::from_be_bytes([chunk[2], chunk[3]])
        };
        let blue = if little_endian {
            u16::from_le_bytes([chunk[4], chunk[5]])
        } else {
            u16::from_be_bytes([chunk[4], chunk[5]])
        };
        rgba.extend_from_slice(&[
            linear_u16_to_srgb_u8(red),
            linear_u16_to_srgb_u8(green),
            linear_u16_to_srgb_u8(blue),
            255,
        ]);
    }

    RgbaImage::from_raw(img_w, img_h, rgba)
        .ok_or_else(|| "LinearRaw DNG preview buffer size mismatch".to_owned())
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn linear_u16_to_srgb_u8(v: u16) -> u8 {
    let x = f32::from(v) / 65535.0;
    let srgb = if x <= 0.003_130_8 {
        x * 12.92
    } else {
        1.055_f32.mul_add(x.powf(1.0 / 2.4), -0.055)
    };
    (srgb.clamp(0.0, 1.0) * 255.0).round() as u8
}

#[allow(clippy::cast_possible_truncation)]
fn u16_to_u8_rounded(v: u16) -> u8 {
    ((u32::from(v) + 128) / 257) as u8
}

fn decode_tiff_rgba8(path: &Path) -> Result<RgbaImage, String> {
    let (img, _meta) = read_tiff_rgb16_unhashed(
        path,
        IoLimits {
            max_pixels: PREVIEW_MAX_DECODE_PIXELS,
        },
    )
    .map_err(|e| format!("failed to decode TIFF preview: {e}"))?;

    let width = img.dims.width();
    let height = img.dims.height();
    let pixel_count = usize::try_from(img.dims.pixel_count())
        .map_err(|_| "TIFF preview dimensions overflow".to_owned())?;
    let mut rgba = Vec::with_capacity(pixel_count.saturating_mul(4));
    for px in img.pixels.as_chunks::<3>().0 {
        let red = u16_to_u8_rounded(px[0]);
        let green = u16_to_u8_rounded(px[1]);
        let blue = u16_to_u8_rounded(px[2]);
        rgba.extend_from_slice(&[red, green, blue, 255]);
    }
    RgbaImage::from_raw(width, height, rgba)
        .ok_or_else(|| "TIFF preview buffer size mismatch".to_owned())
}

fn decode_image_rgba8(path: &Path) -> Result<RgbaImage, String> {
    let img = image::open(path).map_err(|e| format!("failed to decode image preview: {e}"))?;
    Ok(img.to_rgba8())
}

fn fit_within(w: u32, h: u32, max_edge: u32) -> (u32, u32) {
    if w >= h {
        let scaled = ((u64::from(h) * u64::from(max_edge)) / u64::from(w)).max(1);
        let nh = u32::try_from(scaled).unwrap_or(max_edge);
        (max_edge, nh)
    } else {
        let scaled = ((u64::from(w) * u64::from(max_edge)) / u64::from(h)).max(1);
        let nw = u32::try_from(scaled).unwrap_or(max_edge);
        (nw, max_edge)
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, UNIX_EPOCH};

    use bird_core::{ImageDims, TiffCompression};
    use bird_io::{Rgb16Image, write_tiff_rgb16_atomic};

    use super::*;

    fn temp_dir(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "bird_ui_preview_test_{}_{}",
            std::process::id(),
            label
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn pure_red_tiff16_becomes_bgra_0_0_255_255() {
        let dir = temp_dir("red_tiff16");
        let path = dir.join("red.tif");
        let dims = ImageDims::new(4, 2).unwrap();
        let img = Rgb16Image::filled(dims, [65535, 0, 0]).unwrap();
        write_tiff_rgb16_atomic(&path, &img, None, TiffCompression::None, true).unwrap();

        let preview = load_preview(&path, DEFAULT_PREVIEW_MAX_EDGE).unwrap();
        assert_eq!(preview.width, 4);
        assert_eq!(preview.height, 2);
        assert_eq!(
            preview.bgra.len(),
            usize::try_from(preview.width * preview.height * 4).unwrap()
        );
        assert_eq!(&preview.bgra[0..4], &[0, 0, 255, 255]);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn large_image_clamps_to_max_edge_preserving_aspect() {
        let dir = temp_dir("resize");
        let path = dir.join("wide.png");
        let img = RgbaImage::from_pixel(3000, 1500, image::Rgba([0, 255, 0, 255]));
        img.save(&path).unwrap();

        let preview = load_preview(&path, 2048).unwrap();
        assert_eq!(preview.width, 2048);
        assert_eq!(preview.height, 1024);
        assert_eq!(preview.bgra.len(), 2048 * 1024 * 4);
        assert_eq!(&preview.bgra[0..4], &[0, 255, 0, 255]);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn corrupt_file_returns_readable_err() {
        let dir = temp_dir("corrupt");
        let path = dir.join("bad.tif");
        std::fs::write(&path, b"not a valid tiff").unwrap();

        let err = load_preview(&path, 2048).unwrap_err();
        assert_ne!(err, "");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn raw_and_linear_dng_return_unsupported_raw_card() {
        for name in ["IMG_0001.CR3", "IMG_0002.cr3", "photo.linear.dng"] {
            let state = load_preview_state(Path::new(name), 2048);
            match state {
                PreviewState::UnsupportedRawCard { filename, note } => {
                    assert_eq!(filename, name);
                    assert!(note.contains("darktable"));
                }
                _ => panic!("expected UnsupportedRawCard for {name}"),
            }
        }
    }

    #[test]
    fn cache_hits_same_mtime_and_invalidates_on_change() {
        let mut cache = PreviewCache::new(2);
        let t1 = UNIX_EPOCH + Duration::from_secs(100);
        let t2 = UNIX_EPOCH + Duration::from_secs(200);
        let p = PathBuf::from("a.tif");

        cache.insert(p.clone(), t1, PreviewState::Loading);
        assert!(cache.get(&p, t1).is_some());
        assert!(cache.get(&p, t2).is_none());
        assert!(cache.is_empty());
    }

    #[test]
    fn cache_evicts_lru_at_cap() {
        let mut cache = PreviewCache::new(2);
        let t = UNIX_EPOCH + Duration::from_secs(1);
        let a = PathBuf::from("a.tif");
        let b = PathBuf::from("b.tif");
        let c = PathBuf::from("c.tif");

        cache.insert(a.clone(), t, PreviewState::Loading);
        cache.insert(b.clone(), t, PreviewState::Loading);
        // Touch a so b becomes least recently used.
        assert!(cache.get(&a, t).is_some());
        cache.insert(c.clone(), t, PreviewState::Loading);

        assert_eq!(cache.len(), 2);
        assert!(cache.get(&a, t).is_some());
        assert!(cache.get(&b, t).is_none());
        assert!(cache.get(&c, t).is_some());
    }

    fn build_synthetic_linear_dng_le(w: u32, h: u32, rgb: [u16; 3]) -> Vec<u8> {
        let mut out = Vec::new();
        // TIFF header: little-endian, magic 42, IFD0 at offset 8.
        out.extend_from_slice(b"II");
        out.extend_from_slice(&42u16.to_le_bytes());
        out.extend_from_slice(&8u32.to_le_bytes());

        let num_entries: u16 = 9;
        let ifd_start = 8usize;
        let ifd_size = 2 + usize::from(num_entries) * 12 + 4;
        let bps_offset = u32::try_from(ifd_start + ifd_size).unwrap();
        let strip_offset = bps_offset + 6;
        let pixel_bytes_len = w * h * 6;

        out.extend_from_slice(&num_entries.to_le_bytes());
        let mut write_entry = |tag: u16, field_type: u16, count: u32, value: u32| {
            out.extend_from_slice(&tag.to_le_bytes());
            out.extend_from_slice(&field_type.to_le_bytes());
            out.extend_from_slice(&count.to_le_bytes());
            out.extend_from_slice(&value.to_le_bytes());
        };
        write_entry(256, 4, 1, w); // ImageWidth
        write_entry(257, 4, 1, h); // ImageLength
        write_entry(258, 3, 3, bps_offset); // BitsPerSample (3x SHORT)
        write_entry(259, 3, 1, 1); // Compression = None
        write_entry(262, 3, 1, u32::from(LINEAR_RAW_PHOTOMETRIC)); // PhotometricInterpretation = LinearRaw
        write_entry(273, 4, 1, strip_offset); // StripOffsets
        write_entry(277, 3, 1, 3); // SamplesPerPixel = 3
        write_entry(279, 4, 1, pixel_bytes_len); // StripByteCounts
        write_entry(284, 3, 1, 1); // PlanarConfiguration = Chunky
        out.extend_from_slice(&0u32.to_le_bytes()); // Next IFD = 0

        // BitsPerSample values: [16, 16, 16]
        for _ in 0..3 {
            out.extend_from_slice(&16u16.to_le_bytes());
        }
        // Pixel data
        for _ in 0..(w * h) {
            out.extend_from_slice(&rgb[0].to_le_bytes());
            out.extend_from_slice(&rgb[1].to_le_bytes());
            out.extend_from_slice(&rgb[2].to_le_bytes());
        }
        out
    }

    #[test]
    fn cr3_with_embedded_jpeg_extracts_and_decodes_bgra() {
        let dir = temp_dir("cr3_valid");
        let path = dir.join("IMG_0001.CR3");

        let img = image::RgbImage::from_pixel(8, 4, image::Rgb([255, 0, 0]));
        let mut jpeg_bytes = Vec::new();
        let mut cursor = std::io::Cursor::new(&mut jpeg_bytes);
        img.write_to(&mut cursor, ImageFormat::Jpeg).unwrap();

        let mut container = b"\x00\x00\x00\x18ftypcrx \x00\x00\x00\x01crx isom".to_vec();
        container.extend_from_slice(&jpeg_bytes);
        container.extend_from_slice(b"trailing padding bytes");
        std::fs::write(&path, &container).unwrap();

        let preview = load_preview(&path, DEFAULT_PREVIEW_MAX_EDGE).unwrap();
        assert_eq!(preview.width, 8);
        assert_eq!(preview.height, 4);
        assert_eq!(preview.bgra.len(), 8 * 4 * 4);
        // Red JPEG swizzled to BGRA: B low, G low, R high, A == 255.
        assert!(preview.bgra[2] > 200);
        assert!(preview.bgra[0] < 50);
        assert_eq!(preview.bgra[3], 255);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn empty_or_invalid_cr3_falls_back_to_unsupported_raw_card() {
        let dir = temp_dir("cr3_invalid");
        let empty = dir.join("EMPTY.CR3");
        std::fs::write(&empty, b"").unwrap();
        let invalid = dir.join("INVALID.cr3");
        std::fs::write(&invalid, b"not a cr3 container with any jpeg").unwrap();

        for path in [&empty, &invalid] {
            let state = load_preview_state(path, DEFAULT_PREVIEW_MAX_EDGE);
            assert!(
                matches!(state, PreviewState::UnsupportedRawCard { .. }),
                "expected UnsupportedRawCard for {}",
                path.display()
            );
        }

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn linear_dng_decodes_into_valid_bgra_preview() {
        let dir = temp_dir("linear_dng");
        let path = dir.join("capture.linear.dng");
        // Pure red in 16-bit linear RGB.
        let bytes = build_synthetic_linear_dng_le(4, 2, [65535, 0, 0]);
        std::fs::write(&path, &bytes).unwrap();

        let preview = load_preview(&path, DEFAULT_PREVIEW_MAX_EDGE).unwrap();
        assert_eq!(preview.width, 4);
        assert_eq!(preview.height, 2);
        assert_eq!(preview.bgra.len(), 4 * 2 * 4);
        assert_eq!(&preview.bgra[0..4], &[0, 0, 255, 255]);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn u16_to_u8_rounded_matches_nearest_8bit_value() {
        assert_eq!(u16_to_u8_rounded(0), 0);
        assert_eq!(u16_to_u8_rounded(128), 0);
        assert_eq!(u16_to_u8_rounded(129), 1);
        assert_eq!(u16_to_u8_rounded(257), 1);
        assert_eq!(u16_to_u8_rounded(32_768), 128);
        assert_eq!(u16_to_u8_rounded(65_406), 254);
        assert_eq!(u16_to_u8_rounded(65_407), 255);
        assert_eq!(u16_to_u8_rounded(65_535), 255);
    }
}
