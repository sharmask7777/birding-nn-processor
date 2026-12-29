//! Pure-Rust feathered radial center mask generator for Finish detail sharpening.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use bird_core::CropRect;
use image::{Frame, GrayImage, ImageFormat, RgbaImage};

static TEMP_MASK_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Default preview thumbnail max edge (pixels) for the inline auto-mask preview.
const MASK_PREVIEW_MAX_EDGE: u32 = 160;

/// Compute the normalized grayscale value (`0..=255`) for a radial distance `r`
/// measured in half-edge units (`0.0` at center, `1.0` at edge midpoint, `sqrt(2)` at corner).
///
/// Inside `inner = radius_pct / 100.0`, the mask is `255` (full sharpen).
/// Between `inner` and `outer = inner + feather_pct / 100.0`, the mask transitions
/// smoothly using a cosine curve (monotonic non-increasing).
/// Outside `outer`, the mask is `0` (protect smooth background/sky/bokeh).
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn radial_weight_u8(r: f64, radius_pct: u32, feather_pct: u32) -> u8 {
    let inner = f64::from(radius_pct.min(100)) / 100.0;
    let feather = f64::from(feather_pct.min(100)) / 100.0;
    let outer = inner + feather;

    if r <= inner {
        return 255;
    }
    if feather <= 0.0 || r >= outer {
        return 0;
    }
    let t = ((r - inner) / feather).clamp(0.0, 1.0);
    let w = f64::midpoint(1.0, (std::f64::consts::PI * t).cos());
    (w.clamp(0.0, 1.0) * 255.0).round() as u8
}

/// Generate a full-frame feathered radial center mask where:
/// - center = `255` (white = sharpen subject)
/// - outer corners = `0` (black = protect sky/bokeh)
/// - transition = smooth cosine falloff (gray = smooth blend)
///
/// Returns an empty `Vec` if either dimension is zero.
#[must_use]
pub fn generate_center_radial_mask(dims: (u32, u32), radius_pct: u32, feather_pct: u32) -> Vec<u8> {
    generate_radial_mask_in_rect(
        dims,
        CropRect {
            x: 0,
            y: 0,
            width: dims.0,
            height: dims.1,
        },
        radius_pct,
        feather_pct,
    )
}

/// Generate a full-frame grayscale buffer (`full_dims.0 * full_dims.1`) with a feathered
/// radial mask centered inside `target` (matching `bird-pipeline`'s requirement that the
/// mask dimensions always equal the uncropped input dimensions).
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn generate_radial_mask_in_rect(
    full_dims: (u32, u32),
    target: CropRect,
    radius_pct: u32,
    feather_pct: u32,
) -> Vec<u8> {
    let (full_w, full_h) = full_dims;
    if full_w == 0 || full_h == 0 {
        return Vec::new();
    }
    let total = usize::try_from(u64::from(full_w) * u64::from(full_h)).unwrap_or(0);
    if total == 0 {
        return Vec::new();
    }
    let mut buf = vec![0u8; total];

    let x0 = target.x.min(full_w);
    let y0 = target.y.min(full_h);
    let x1 = x0.saturating_add(target.width).min(full_w);
    let y1 = y0.saturating_add(target.height).min(full_h);
    if x1 <= x0 || y1 <= y0 {
        return buf;
    }

    let rect_w = f64::from(x1 - x0);
    let rect_h = f64::from(y1 - y0);
    let cx = (rect_w - 1.0).mul_add(0.5, f64::from(x0));
    let cy = (rect_h - 1.0).mul_add(0.5, f64::from(y0));
    let half_w = ((rect_w - 1.0) * 0.5).max(1.0);
    let half_h = ((rect_h - 1.0) * 0.5).max(1.0);

    let full_w_usize = full_w as usize;
    for y in y0..y1 {
        let ny = (f64::from(y) - cy) / half_h;
        let row_offset = (y as usize) * full_w_usize;
        for x in x0..x1 {
            let nx = (f64::from(x) - cx) / half_w;
            let r = nx.hypot(ny);
            buf[row_offset + x as usize] = radial_weight_u8(r, radius_pct, feather_pct);
        }
    }
    buf
}

/// Write a full-frame feathered radial center mask as an 8-bit grayscale PNG.
///
/// # Errors
/// Returns a readable error if dimensions are empty or writing the PNG fails.
#[allow(dead_code)]
pub fn write_center_mask_png(
    path: &Path,
    dims: (u32, u32),
    radius_pct: u32,
    feather_pct: u32,
) -> Result<(), String> {
    write_auto_mask_png(path, dims, None, radius_pct, feather_pct)
}

/// Write a full-frame auto-center mask PNG optionally centered within `crop`.
///
/// The saved PNG always has dimensions `full_dims` so it satisfies `bird-pipeline`'s
/// exact-dimension check before `bird-pipeline` crops the image and mask together.
///
/// # Errors
/// Returns a readable error if dimensions are empty, the buffer fails to construct,
/// or saving the PNG fails.
pub fn write_auto_mask_png(
    path: &Path,
    full_dims: (u32, u32),
    crop: Option<CropRect>,
    radius_pct: u32,
    feather_pct: u32,
) -> Result<(), String> {
    let (w, h) = full_dims;
    if w == 0 || h == 0 {
        return Err("cannot generate mask for zero-sized image".to_string());
    }
    let target = crop.unwrap_or(CropRect {
        x: 0,
        y: 0,
        width: w,
        height: h,
    });
    let data = generate_radial_mask_in_rect(full_dims, target, radius_pct, feather_pct);
    let img = GrayImage::from_raw(w, h, data)
        .ok_or_else(|| "auto center mask buffer size mismatch".to_string())?;
    img.save_with_format(path, ImageFormat::Png)
        .map_err(|e| format!("failed to write auto center mask PNG: {e}"))
}

/// Allocate a unique temporary PNG path for an auto-generated mask.
#[must_use]
pub fn next_auto_mask_temp_path() -> PathBuf {
    let seq = TEMP_MASK_COUNTER.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!(
        "birdproc_auto_mask_{}_{seq}.png",
        std::process::id()
    ))
}

/// Build a compact grayscale [`gpui::RenderImage`] thumbnail visualizing the auto-center mask.
///
/// When `crop` is active, the thumbnail renders the mask as it applies inside the cropped view;
/// otherwise it renders the full aspect ratio of `dims` (defaulting to `3:2` when unknown).
#[must_use]
pub fn build_mask_preview_image(
    dims: Option<(u32, u32)>,
    crop: Option<CropRect>,
    radius_pct: u32,
    feather_pct: u32,
) -> Option<gpui::RenderImage> {
    let (src_w, src_h) = crop
        .map(|c| (c.width.max(1), c.height.max(1)))
        .or(dims)
        .unwrap_or((3, 2));
    let (tw, th) = fit_preview_dims(src_w, src_h, MASK_PREVIEW_MAX_EDGE);
    let gray = generate_center_radial_mask((tw, th), radius_pct, feather_pct);
    let mut bgra = Vec::with_capacity(gray.len().saturating_mul(4));
    for v in gray {
        bgra.extend_from_slice(&[v, v, v, 255]);
    }
    let img = RgbaImage::from_raw(tw, th, bgra)?;
    Some(gpui::RenderImage::new(vec![Frame::new(img)]))
}

fn fit_preview_dims(w: u32, h: u32, max_edge: u32) -> (u32, u32) {
    if w >= h {
        let nh = u32::try_from(((u64::from(h) * u64::from(max_edge)) / u64::from(w)).max(1))
            .unwrap_or(max_edge);
        (max_edge, nh)
    } else {
        let nw = u32::try_from(((u64::from(w) * u64::from(max_edge)) / u64::from(h)).max(1))
            .unwrap_or(max_edge);
        (nw, max_edge)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn center_is_255_and_corners_are_0() {
        let (w, h) = (101, 67);
        let mask = generate_center_radial_mask((w, h), 50, 25);
        assert_eq!(mask.len(), (w * h) as usize);

        let center = mask[((h / 2) * w + (w / 2)) as usize];
        assert_eq!(center, 255);

        let corners = [
            mask[0],
            mask[(w - 1) as usize],
            mask[((h - 1) * w) as usize],
            mask[((h - 1) * w + (w - 1)) as usize],
        ];
        for (idx, val) in corners.into_iter().enumerate() {
            assert_eq!(val, 0, "corner {idx} should be 0");
        }
    }

    #[test]
    fn falloff_from_center_to_edge_is_monotonic_non_increasing() {
        let (w, h) = (201, 101);
        let mask = generate_center_radial_mask((w, h), 30, 40);
        let mid_y = (h / 2) as usize;
        let mid_x = (w / 2) as usize;

        // Horizontal outward from center to right edge.
        let mut prev = mask[mid_y * w as usize + mid_x];
        assert_eq!(prev, 255);
        for x in mid_x..(w as usize) {
            let val = mask[mid_y * w as usize + x];
            assert!(val <= prev, "mask increased at x={x}: {val} > {prev}");
            prev = val;
        }
        assert_eq!(prev, 0);

        // Diagonal outward from center to bottom-right corner.
        let mut prev_diag = mask[mid_y * w as usize + mid_x];
        for step in 0..=(h / 2) as usize {
            let y = mid_y + step;
            let x = mid_x + step * 2;
            let val = mask[y * w as usize + x];
            assert!(val <= prev_diag, "diagonal increased at step={step}");
            prev_diag = val;
        }
        assert_eq!(prev_diag, 0);
    }

    #[test]
    fn zero_feather_produces_binary_mask() {
        let mask = generate_center_radial_mask((51, 51), 50, 0);
        assert!(mask.iter().all(|&v| v == 0 || v == 255));
        assert_eq!(mask[25 * 51 + 25], 255);
        assert_eq!(mask[0], 0);
    }

    #[test]
    fn zero_dims_returns_empty_and_write_fails() {
        assert_eq!(generate_center_radial_mask((0, 10), 50, 25), [] as [u8; 0]);
        assert_eq!(generate_center_radial_mask((10, 0), 50, 25), [] as [u8; 0]);
        let path = std::env::temp_dir().join("bird_ui_mask_zero_should_not_exist.png");
        assert!(write_center_mask_png(&path, (0, 10), 50, 25).is_err());
    }

    #[test]
    fn png_roundtrip_matches_generated_mask() {
        let dir =
            std::env::temp_dir().join(format!("bird_ui_mask_gen_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("center_mask.png");

        let dims = (64, 48);
        let expected = generate_center_radial_mask(dims, 45, 30);
        write_center_mask_png(&path, dims, 45, 30).unwrap();

        let decoded = image::open(&path).unwrap().to_luma8();
        assert_eq!(decoded.dimensions(), dims);
        assert_eq!(decoded.as_raw(), &expected);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn cropped_auto_mask_keeps_full_dims_and_centers_inside_crop() {
        let full_dims = (100, 100);
        let crop = CropRect {
            x: 0,
            y: 0,
            width: 41,
            height: 41,
        };
        let mask = generate_radial_mask_in_rect(full_dims, crop, 40, 20);
        assert_eq!(mask.len(), 10_000);
        // Center of the top-left crop (20, 20) must be white (255).
        assert_eq!(mask[20 * 100 + 20], 255);
        // Far corner outside the crop (90, 90) must be black (0).
        assert_eq!(mask[90 * 100 + 90], 0);
        // Corner inside the crop (0, 0) must be black (0).
        assert_eq!(mask[0], 0);
    }
}
