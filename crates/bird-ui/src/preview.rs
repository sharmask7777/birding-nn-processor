//! Background BGRA preview decoding and mtime-invalidated LRU cache.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use bird_io::{IoLimits, read_tiff_rgb16_unhashed};
use image::imageops::{FilterType, resize};
use image::{Frame, RgbaImage};

/// Default maximum edge length (in pixels) for UI preview textures.
pub const DEFAULT_PREVIEW_MAX_EDGE: u32 = 2048;

/// Default maximum number of cached previews.
pub const DEFAULT_PREVIEW_CACHE_CAP: usize = 8;

/// Maximum pixel count allowed when decoding a preview TIFF.
pub const PREVIEW_MAX_DECODE_PIXELS: u64 = 100_000_000;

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
    if is_unsupported_raw(path) {
        return Err("RAW/linear DNG files must be opened in darktable for preview".to_owned());
    }

    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map_or_default(str::to_ascii_lowercase);

    let rgba = match ext.as_str() {
        "tif" | "tiff" => decode_tiff_rgba8(path)?,
        "png" | "jpg" | "jpeg" => decode_image_rgba8(path)?,
        other => return Err(format!("unsupported preview format '.{other}'")),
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

/// Resolves a preview path into a [`PreviewState`], returning `UnsupportedRawCard`
/// for `.CR3` and `.linear.dng` instead of `Failed`.
pub fn load_preview_state(path: &Path, max_edge: u32) -> PreviewState {
    if is_unsupported_raw(path) {
        return unsupported_raw_card(path);
    }
    match load_preview(path, max_edge) {
        Ok(preview) => preview.into_render_image().map_or_else(
            || PreviewState::Failed("failed to construct preview RenderImage".to_owned()),
            |render| PreviewState::Ready(Arc::new(render)),
        ),
        Err(msg) => PreviewState::Failed(msg),
    }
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
        let red = (px[0] >> 8) as u8;
        let green = (px[1] >> 8) as u8;
        let blue = (px[2] >> 8) as u8;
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
}
