#![forbid(unsafe_code)]
#![allow(
    clippy::print_stdout,
    clippy::print_stderr,
    clippy::suboptimal_flops,
    clippy::similar_names,
    clippy::many_single_char_names
)]
//! Pure-Rust TIFF colour-gate comparison helper for the Prepare workflow.
//!
//! Computes:
//! - dimension equality
//! - grey-card channel ratio drift (%)
//! - highlight clipping delta (%)
//! - 24-patch CIEDE2000 (ΔE2000) mean and max

use std::fs::File;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::Parser;
use serde::{Deserialize, Serialize};
use tiff::decoder::{Decoder, DecodingResult};

/// Maximum allowed grey-card channel ratio drift (%).
const MAX_GREY_DRIFT_PCT: f64 = 3.0;
/// Maximum allowed additional clipped pixel percentage (%).
const MAX_CLIP_DELTA_PCT: f64 = 0.1;
/// Maximum allowed mean CIEDE2000 across colour-chart patches.
const MAX_DE2000_MEAN: f64 = 2.0;
/// Maximum allowed per-patch CIEDE2000 across colour-chart patches.
const MAX_DE2000_MAX: f64 = 5.0;

#[derive(Debug, Parser)]
#[command(name = "bird-qa", version, about)]
struct Args {
    /// Reference 16-bit/8-bit sRGB TIFF rendered from the original CR3.
    #[arg(long = "ref")]
    reference: PathBuf,
    /// Test 16-bit/8-bit sRGB TIFF rendered from the prepared linear DNG.
    #[arg(long)]
    test: PathBuf,
    /// Optional JSON file listing patch rectangles (and optional grey patch index).
    #[arg(long)]
    patches: Option<PathBuf>,
}

/// A rectangular patch region in image pixels.
#[derive(Debug, Clone, Deserialize)]
struct PatchRect {
    /// Optional human-readable patch name.
    name: Option<String>,
    x: u32,
    y: u32,
    w: u32,
    h: u32,
}

/// Patch specification JSON schema.
#[derive(Debug, Clone, Deserialize)]
struct PatchFile {
    /// Optional explicit grey-card patch rectangle; defaults to patch 21 or first patch if absent.
    grey: Option<PatchRect>,
    /// Colour-chart patch rectangles.
    #[serde(default)]
    patches: Vec<PatchRect>,
}

/// Normalized linear/display RGB image stored as `f64` in `[0.0, 1.0]`.
#[derive(Debug, Clone)]
struct RgbImage {
    width: u32,
    height: u32,
    pixels: Vec<[f64; 3]>,
}

/// Colour-gate evaluation report printed as JSON on stdout.
#[derive(Debug, Clone, Serialize)]
struct QaReport {
    passed: bool,
    dimensions_match: bool,
    ref_dims: [u32; 2],
    test_dims: [u32; 2],
    grey_ratio_drift_pct: f64,
    ref_clipped_pct: f64,
    test_clipped_pct: f64,
    clipping_delta_pct: f64,
    de2000_mean: f64,
    de2000_max: f64,
    patch_count: usize,
    failures: Vec<String>,
}

fn load_tiff_rgb(path: &Path) -> Result<RgbImage, String> {
    let file = File::open(path).map_err(|e| format!("failed to open {}: {e}", path.display()))?;
    let mut decoder = Decoder::new(file)
        .map_err(|e| format!("failed to decode TIFF header {}: {e}", path.display()))?;
    let (width, height) = decoder
        .dimensions()
        .map_err(|e| format!("failed to read dimensions {}: {e}", path.display()))?;
    let decoded = decoder
        .read_image()
        .map_err(|e| format!("failed to read pixels {}: {e}", path.display()))?;

    let pixel_count = usize::try_from(u64::from(width) * u64::from(height))
        .map_err(|_| "image dimensions overflow usize".to_owned())?;

    let pixels = match decoded {
        DecodingResult::U8(buf) => extract_rgb_u8(&buf, pixel_count)?,
        DecodingResult::U16(buf) => extract_rgb_u16(&buf, pixel_count)?,
        _ => {
            return Err(format!(
                "unsupported TIFF sample format in {} (expected 8-bit or 16-bit RGB/RGBA)",
                path.display()
            ));
        }
    };

    Ok(RgbImage {
        width,
        height,
        pixels,
    })
}

fn extract_rgb_u8(buf: &[u8], pixel_count: usize) -> Result<Vec<[f64; 3]>, String> {
    let channels = buf.len().checked_div(pixel_count).unwrap_or(0);
    if channels < 3 || channels * pixel_count != buf.len() {
        return Err(format!(
            "unexpected u8 buffer length {} for {pixel_count} pixels",
            buf.len()
        ));
    }
    let mut out = Vec::with_capacity(pixel_count);
    for i in 0..pixel_count {
        let base = i * channels;
        out.push([
            f64::from(buf[base]) / 255.0,
            f64::from(buf[base + 1]) / 255.0,
            f64::from(buf[base + 2]) / 255.0,
        ]);
    }
    Ok(out)
}

fn extract_rgb_u16(buf: &[u16], pixel_count: usize) -> Result<Vec<[f64; 3]>, String> {
    let channels = buf.len().checked_div(pixel_count).unwrap_or(0);
    if channels < 3 || channels * pixel_count != buf.len() {
        return Err(format!(
            "unexpected u16 buffer length {} for {pixel_count} pixels",
            buf.len()
        ));
    }
    let mut out = Vec::with_capacity(pixel_count);
    for i in 0..pixel_count {
        let base = i * channels;
        out.push([
            f64::from(buf[base]) / 65535.0,
            f64::from(buf[base + 1]) / 65535.0,
            f64::from(buf[base + 2]) / 65535.0,
        ]);
    }
    Ok(out)
}

fn mean_rgb(img: &RgbImage, rect: &PatchRect) -> Result<[f64; 3], String> {
    if rect.w == 0 || rect.h == 0 {
        return Err("patch rectangle must have non-zero width and height".to_owned());
    }
    let x_end = rect
        .x
        .checked_add(rect.w)
        .ok_or_else(|| "patch x+w overflow".to_owned())?;
    let y_end = rect
        .y
        .checked_add(rect.h)
        .ok_or_else(|| "patch y+h overflow".to_owned())?;
    if x_end > img.width || y_end > img.height {
        let label = rect.name.as_deref().unwrap_or("unnamed");
        return Err(format!(
            "patch '{label}' ({},{},{}x{}) exceeds image {}x{}",
            rect.x, rect.y, rect.w, rect.h, img.width, img.height
        ));
    }

    let mut sum = [0.0_f64; 3];
    let mut count = 0u64;
    for y in rect.y..y_end {
        let row = usize::try_from(y).map_err(|_| "row overflow".to_owned())?;
        let w = usize::try_from(img.width).map_err(|_| "width overflow".to_owned())?;
        for x in rect.x..x_end {
            let col = usize::try_from(x).map_err(|_| "col overflow".to_owned())?;
            let px = img.pixels[row * w + col];
            sum[0] += px[0];
            sum[1] += px[1];
            sum[2] += px[2];
            count += 1;
        }
    }
    let n = f64::from(u32::try_from(count).unwrap_or(u32::MAX));
    Ok([sum[0] / n, sum[1] / n, sum[2] / n])
}

/// Percentage of pixels with any channel at or above the clipping threshold (`>= 0.9999`).
fn clipped_percent(img: &RgbImage) -> f64 {
    if img.pixels.is_empty() {
        return 0.0;
    }
    let clipped = img
        .pixels
        .iter()
        .filter(|px| px[0] >= 0.9999 || px[1] >= 0.9999 || px[2] >= 0.9999)
        .count();
    #[allow(clippy::cast_precision_loss)]
    let pct = (clipped as f64 / img.pixels.len() as f64) * 100.0;
    pct
}

/// Maximum percentage drift across R, G, B channel means relative to `reference`.
fn grey_drift_percent(reference: [f64; 3], test: [f64; 3]) -> f64 {
    let mut max_drift = 0.0_f64;
    for c in 0..3 {
        let denom = reference[c].abs().max(1e-6);
        let drift = ((test[c] - reference[c]).abs() / denom) * 100.0;
        if drift > max_drift {
            max_drift = drift;
        }
    }
    max_drift
}

fn srgb_to_linear(v: f64) -> f64 {
    if v <= 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

/// Converts sRGB `[0, 1]` to CIE L*a*b* (D65 reference white).
fn srgb_to_lab(rgb: [f64; 3]) -> [f64; 3] {
    let r = srgb_to_linear(rgb[0].clamp(0.0, 1.0));
    let g = srgb_to_linear(rgb[1].clamp(0.0, 1.0));
    let b = srgb_to_linear(rgb[2].clamp(0.0, 1.0));

    // sRGB D65 -> XYZ
    let x = 0.412_456_4 * r + 0.357_576_1 * g + 0.180_437_5 * b;
    let y = 0.212_672_9 * r + 0.715_152_2 * g + 0.072_175_0 * b;
    let z = 0.019_333_9 * r + 0.119_192_0 * g + 0.950_304_1 * b;

    // Normalize by D65 white point
    let fx = lab_f(x / 0.950_47);
    let fy = lab_f(y / 1.000_00);
    let fz = lab_f(z / 1.088_83);

    [116.0 * fy - 16.0, 500.0 * (fx - fy), 200.0 * (fy - fz)]
}

fn lab_f(t: f64) -> f64 {
    const DELTA: f64 = 6.0 / 29.0;
    if t > DELTA * DELTA * DELTA {
        t.cbrt()
    } else {
        t / (3.0 * DELTA * DELTA) + 4.0 / 29.0
    }
}

/// Computes CIEDE2000 colour difference between two CIE L*a*b* colours.
#[allow(clippy::many_single_char_names)]
fn delta_e_2000(lab1: [f64; 3], lab2: [f64; 3]) -> f64 {
    let [l1, a1, b1] = lab1;
    let [l2, a2, b2] = lab2;

    let c1 = a1.hypot(b1);
    let c2 = a2.hypot(b2);
    let c_bar = f64::midpoint(c1, c2);
    let c_bar7 = c_bar.powi(7);
    let g = 0.5 * (1.0 - (c_bar7 / (c_bar7 + 25.0_f64.powi(7))).sqrt());

    let a1p = (1.0 + g) * a1;
    let a2p = (1.0 + g) * a2;
    let c1p = a1p.hypot(b1);
    let c2p = a2p.hypot(b2);

    let h1p = hue_deg(b1, a1p);
    let h2p = hue_deg(b2, a2p);

    let dlp = l2 - l1;
    let dcp = c2p - c1p;

    let dhp_deg = if c1p * c2p == 0.0 {
        0.0
    } else {
        let diff = h2p - h1p;
        if diff.abs() <= 180.0 {
            diff
        } else if diff > 180.0 {
            diff - 360.0
        } else {
            diff + 360.0
        }
    };
    let dhp = 2.0 * (c1p * c2p).sqrt() * (dhp_deg.to_radians() * 0.5).sin();

    let l_bar_p = f64::midpoint(l1, l2);
    let c_bar_p = f64::midpoint(c1p, c2p);

    let h_bar_p_deg = if c1p * c2p == 0.0 {
        h1p + h2p
    } else if (h1p - h2p).abs() <= 180.0 {
        f64::midpoint(h1p, h2p)
    } else if h1p + h2p < 360.0 {
        0.5 * (h1p + h2p + 360.0)
    } else {
        0.5 * (h1p + h2p - 360.0)
    };

    let t = 1.0 - 0.17 * (h_bar_p_deg - 30.0).to_radians().cos()
        + 0.24 * (2.0 * h_bar_p_deg).to_radians().cos()
        + 0.32 * (3.0 * h_bar_p_deg + 6.0).to_radians().cos()
        - 0.20 * (4.0 * h_bar_p_deg - 63.0).to_radians().cos();

    let d_theta = 30.0 * (-((h_bar_p_deg - 275.0) / 25.0).powi(2)).exp();
    let c_bar_p7 = c_bar_p.powi(7);
    let rc = 2.0 * (c_bar_p7 / (c_bar_p7 + 25.0_f64.powi(7))).sqrt();
    let l50_sq = (l_bar_p - 50.0).powi(2);
    let sl = 1.0 + (0.015 * l50_sq) / (20.0 + l50_sq).sqrt();
    let sc = 1.0 + 0.045 * c_bar_p;
    let sh = 1.0 + 0.015 * c_bar_p * t;
    let rt = -(2.0 * d_theta).to_radians().sin() * rc;

    let tl = dlp / sl;
    let tc = dcp / sc;
    let th = dhp / sh;
    (tl * tl + tc * tc + th * th + rt * tc * th).max(0.0).sqrt()
}

fn hue_deg(b: f64, ap: f64) -> f64 {
    if b == 0.0 && ap == 0.0 {
        return 0.0;
    }
    let deg = b.atan2(ap).to_degrees();
    if deg < 0.0 { deg + 360.0 } else { deg }
}

fn evaluate(
    reference: &RgbImage,
    test: &RgbImage,
    patch_file: Option<&PatchFile>,
) -> Result<QaReport, String> {
    let dimensions_match = reference.width == test.width && reference.height == test.height;
    let ref_clipped_pct = clipped_percent(reference);
    let test_clipped_pct = clipped_percent(test);
    let clipping_delta_pct = test_clipped_pct - ref_clipped_pct;

    let mut failures = Vec::new();
    if !dimensions_match {
        failures.push(format!(
            "dimension mismatch: ref {}x{} vs test {}x{}",
            reference.width, reference.height, test.width, test.height
        ));
    }

    let (grey_ratio_drift_pct, de2000_mean, de2000_max, patch_count) = if dimensions_match {
        if let Some(pf) = patch_file {
            let grey_rect = pf.grey.as_ref().or_else(|| pf.patches.first());
            let grey_drift = if let Some(gr) = grey_rect {
                let r_mean = mean_rgb(reference, gr)?;
                let t_mean = mean_rgb(test, gr)?;
                grey_drift_percent(r_mean, t_mean)
            } else {
                grey_drift_percent(global_mean(reference), global_mean(test))
            };

            let mut sum_de = 0.0_f64;
            let mut max_de = 0.0_f64;
            for rect in &pf.patches {
                let r_lab = srgb_to_lab(mean_rgb(reference, rect)?);
                let t_lab = srgb_to_lab(mean_rgb(test, rect)?);
                let de = delta_e_2000(r_lab, t_lab);
                sum_de += de;
                if de > max_de {
                    max_de = de;
                }
            }
            let mean_de = if pf.patches.is_empty() {
                0.0
            } else {
                #[allow(clippy::cast_precision_loss)]
                let m = sum_de / pf.patches.len() as f64;
                m
            };
            (grey_drift, mean_de, max_de, pf.patches.len())
        } else {
            let r_mean = global_mean(reference);
            let t_mean = global_mean(test);
            let de = delta_e_2000(srgb_to_lab(r_mean), srgb_to_lab(t_mean));
            (grey_drift_percent(r_mean, t_mean), de, de, 0)
        }
    } else {
        (0.0, 0.0, 0.0, 0)
    };

    if grey_ratio_drift_pct > MAX_GREY_DRIFT_PCT {
        failures.push(format!(
            "grey ratio drift {grey_ratio_drift_pct:.3}% exceeds {MAX_GREY_DRIFT_PCT:.1}%"
        ));
    }
    if clipping_delta_pct > MAX_CLIP_DELTA_PCT {
        failures.push(format!(
            "clipping delta {clipping_delta_pct:.3}% exceeds {MAX_CLIP_DELTA_PCT:.1}%"
        ));
    }
    if patch_count > 0 {
        if de2000_mean > MAX_DE2000_MEAN {
            failures.push(format!(
                "deltaE2000 mean {de2000_mean:.3} exceeds {MAX_DE2000_MEAN:.1}"
            ));
        }
        if de2000_max > MAX_DE2000_MAX {
            failures.push(format!(
                "deltaE2000 max {de2000_max:.3} exceeds {MAX_DE2000_MAX:.1}"
            ));
        }
    }

    Ok(QaReport {
        passed: failures.is_empty(),
        dimensions_match,
        ref_dims: [reference.width, reference.height],
        test_dims: [test.width, test.height],
        grey_ratio_drift_pct,
        ref_clipped_pct,
        test_clipped_pct,
        clipping_delta_pct,
        de2000_mean,
        de2000_max,
        patch_count,
        failures,
    })
}

fn global_mean(img: &RgbImage) -> [f64; 3] {
    if img.pixels.is_empty() {
        return [0.0; 3];
    }
    let mut sum = [0.0_f64; 3];
    for px in &img.pixels {
        sum[0] += px[0];
        sum[1] += px[1];
        sum[2] += px[2];
    }
    #[allow(clippy::cast_precision_loss)]
    let n = img.pixels.len() as f64;
    [sum[0] / n, sum[1] / n, sum[2] / n]
}

fn run(args: &Args) -> Result<bool, String> {
    let reference = load_tiff_rgb(&args.reference)?;
    let test = load_tiff_rgb(&args.test)?;
    let patch_file = match &args.patches {
        Some(path) => {
            let text = std::fs::read_to_string(path)
                .map_err(|e| format!("failed to read patches {}: {e}", path.display()))?;
            let parsed: PatchFile = serde_json::from_str(&text)
                .map_err(|e| format!("failed to parse patches {}: {e}", path.display()))?;
            Some(parsed)
        }
        None => None,
    };

    let report = evaluate(&reference, &test, patch_file.as_ref())?;
    let json = serde_json::to_string_pretty(&report)
        .map_err(|e| format!("failed to serialize QA report: {e}"))?;
    println!("{json}");
    Ok(report.passed)
}

fn main() -> ExitCode {
    let args = Args::parse();
    match run(&args) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(err) => {
            eprintln!("error: {err}");
            ExitCode::from(1)
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn solid_image(width: u32, height: u32, rgb: [f64; 3]) -> RgbImage {
        let count = usize::try_from(width * height).unwrap_or(0);
        RgbImage {
            width,
            height,
            pixels: vec![rgb; count],
        }
    }

    #[test]
    fn identical_images_pass_with_zero_error() {
        let img = solid_image(8, 8, [0.5, 0.5, 0.5]);
        let patches = PatchFile {
            grey: Some(PatchRect {
                name: Some("grey".to_owned()),
                x: 0,
                y: 0,
                w: 4,
                h: 4,
            }),
            patches: vec![PatchRect {
                name: Some("p1".to_owned()),
                x: 4,
                y: 4,
                w: 4,
                h: 4,
            }],
        };
        let report = evaluate(&img, &img, Some(&patches)).unwrap();
        assert!(report.passed);
        assert!(report.dimensions_match);
        assert!((report.grey_ratio_drift_pct - 0.0).abs() < 1e-9);
        assert!((report.clipping_delta_pct - 0.0).abs() < 1e-9);
        assert!((report.de2000_mean - 0.0).abs() < 1e-9);
        assert!((report.de2000_max - 0.0).abs() < 1e-9);
    }

    #[test]
    fn shifted_rgb_patch_fails_gate() {
        let reference = solid_image(8, 8, [0.5, 0.5, 0.5]);
        let test = solid_image(8, 8, [0.7, 0.4, 0.3]);
        let patches = PatchFile {
            grey: Some(PatchRect {
                name: Some("grey".to_owned()),
                x: 0,
                y: 0,
                w: 4,
                h: 4,
            }),
            patches: vec![PatchRect {
                name: Some("p1".to_owned()),
                x: 0,
                y: 0,
                w: 8,
                h: 8,
            }],
        };
        let report = evaluate(&reference, &test, Some(&patches)).unwrap();
        assert!(!report.passed);
        assert!(report.grey_ratio_drift_pct > MAX_GREY_DRIFT_PCT);
        assert!(report.de2000_mean > MAX_DE2000_MEAN);
        assert!(report.de2000_max > MAX_DE2000_MAX);
    }

    #[test]
    fn clipping_increase_fails_gate() {
        let reference = solid_image(10, 10, [0.8, 0.8, 0.8]);
        let mut test = solid_image(10, 10, [0.8, 0.8, 0.8]);
        test.pixels[0] = [1.0, 1.0, 1.0]; // 1% clipped
        let report = evaluate(&reference, &test, None).unwrap();
        assert!(!report.passed);
        assert!(report.clipping_delta_pct > MAX_CLIP_DELTA_PCT);
    }
}
