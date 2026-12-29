//! Verified `okeinla` (`bayer_v1`) ONNX model contract and `match_gain` helper.
//!
//! Verified against `rawdenoise-okeinla/config.json` and `model_bayer.onnx`:
//! - Input tensor: `[1, 4, 512, 512]` `f32` (packed RGGB quads: R, G1, G2, B)
//! - Output tensor: `[1, 3, 1024, 1024]` `f32` (`DepthToSpace(blocksize=2, mode=CRD)`)
//! - Attributes:
//!   - `input_kind = "bayer_v1"`
//!   - `bayer_orientation = "force_rggb"`
//!   - `edge_pad = "mirror_cropped"`
//!   - `wb_norm = "none"`
//!   - `output_scale = "match_gain"`
//!   - `coreml_format = "mlprogram"`
//!
//! `match_gain` equation (zero/tiny-luminance guarded):
//! - `mean_in = mean_{qy < valid_quad_h, qx < valid_quad_w}((R + G1 + G2 + B) / 4)`
//! - `mean_out = mean_{y < 2*valid_quad_h, x < 2*valid_quad_w}((R + G + B) / 3)`
//! - If `mean_in <= 1e-6` or `mean_out <= 1e-6` or non-finite, skip scaling.
//! - Otherwise multiply output RGB samples by `gain = mean_in / mean_out`.

/// Input quad tile edge length (`[1, 4, 512, 512]` RGGB quads).
pub const RAW_QUAD_TILE: u32 = 512;

/// Output sensor-space tile edge length (`[1, 3, 1024, 1024]` linear RGB).
pub const RAW_SENSOR_TILE: u32 = RAW_QUAD_TILE * 2;

/// Input channel count for packed RGGB quads.
pub const RAW_INPUT_CHANNELS: usize = 4;

/// Output channel count for linear RGB.
pub const RAW_OUTPUT_CHANNELS: usize = 3;

/// Expected `input_kind` attribute in the model contract.
pub const INPUT_KIND: &str = "bayer_v1";

/// Expected `bayer_orientation` attribute in the model contract.
pub const BAYER_ORIENTATION: &str = "force_rggb";

/// Expected `edge_pad` attribute in the model contract.
pub const EDGE_PAD: &str = "mirror_cropped";

/// Expected `wb_norm` attribute in the model contract.
pub const WB_NORM: &str = "none";

/// Expected `output_scale` attribute in the model contract.
pub const OUTPUT_SCALE: &str = "match_gain";

/// Minimum luminance threshold below which `match_gain` is skipped to avoid division by zero.
pub const MATCH_GAIN_MIN_LUMINANCE: f32 = 1e-6;

/// Apply `match_gain` scaling to an NCHW `[1, 3, 1024, 1024]` output tile in place.
///
/// Returns `true` if scaling was applied, or `false` if skipped due to zero/tiny luminance.
#[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
pub fn apply_match_gain(
    input_quad_nchw: &[f32],
    output_rgb_nchw: &mut [f32],
    valid_quad_w: u32,
    valid_quad_h: u32,
) -> bool {
    let qt = RAW_QUAD_TILE as usize;
    let q_hw = qt * qt;
    let st = RAW_SENSOR_TILE as usize;
    let s_hw = st * st;

    let vw = (valid_quad_w as usize).min(qt);
    let vh = (valid_quad_h as usize).min(qt);
    if vw == 0 || vh == 0 {
        return false;
    }

    let mut in_sum = 0.0f64;
    for qy in 0..vh {
        let row = qy * qt;
        for qx in 0..vw {
            let i = row + qx;
            let r = f64::from(input_quad_nchw[i]);
            let g1 = f64::from(input_quad_nchw[q_hw + i]);
            let g2 = f64::from(input_quad_nchw[2 * q_hw + i]);
            let b = f64::from(input_quad_nchw[3 * q_hw + i]);
            in_sum = (r + g1 + g2 + b).mul_add(0.25, in_sum);
        }
    }
    let in_count = (vw * vh) as f64;
    let mean_in = (in_sum / in_count) as f32;
    if !mean_in.is_finite() || mean_in <= MATCH_GAIN_MIN_LUMINANCE {
        return false;
    }

    let vsw = vw * 2;
    let vsh = vh * 2;
    let mut out_sum = 0.0f64;
    for y in 0..vsh {
        let row = y * st;
        for x in 0..vsw {
            let i = row + x;
            let r = f64::from(output_rgb_nchw[i]);
            let g = f64::from(output_rgb_nchw[s_hw + i]);
            let b = f64::from(output_rgb_nchw[2 * s_hw + i]);
            out_sum += (r + g + b) / 3.0;
        }
    }
    let out_count = (vsw * vsh) as f64;
    let mean_out = (out_sum / out_count) as f32;
    if !mean_out.is_finite() || mean_out <= MATCH_GAIN_MIN_LUMINANCE {
        return false;
    }

    let gain = mean_in / mean_out;
    if !gain.is_finite() {
        return false;
    }
    for v in output_rgb_nchw.iter_mut() {
        *v *= gain;
    }
    true
}
