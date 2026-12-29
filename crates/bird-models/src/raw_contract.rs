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
//! `match_gain` equation (zero/tiny-luminance guarded, matching darktable's
//! `restore_raw_bayer.c::_bayer_gain_match`):
//! - Average each CFA colour equally so green is not double-counted:
//!   `mean_in = (mean_R + 0.5 * (mean_G1 + mean_G2) + mean_B) / 3`
//! - `mean_out = mean_{y < 2*valid_quad_h, x < 2*valid_quad_w}((R + G + B) / 3)`
//! - Allow negative `gain`: `okeinla`/`RawNIND` output scale and sign are arbitrary
//!   by design (the training post-step absorbs it). Guard against near-zero
//!   `mean_out` **relative** to `|mean_in|` (`thr = 1e-6 * |mean_in|`).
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
/// Allows negative gain because `okeinla`/`RawNIND` output tensors may carry an
/// arbitrary learned scale and inverted sign (matching darktable's
/// `src/common/ai/restore_raw_bayer.c::_bayer_gain_match`).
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

    let mut r_sum = 0.0f64;
    let mut g1_sum = 0.0f64;
    let mut g2_sum = 0.0f64;
    let mut b_sum = 0.0f64;
    for qy in 0..vh {
        let row = qy * qt;
        for qx in 0..vw {
            let i = row + qx;
            r_sum += f64::from(input_quad_nchw[i]);
            g1_sum += f64::from(input_quad_nchw[q_hw + i]);
            g2_sum += f64::from(input_quad_nchw[2 * q_hw + i]);
            b_sum += f64::from(input_quad_nchw[3 * q_hw + i]);
        }
    }
    let in_count = (vw * vh) as f64;
    let mean_r = r_sum / in_count;
    let mean_g = f64::midpoint(g1_sum, g2_sum) / in_count;
    let mean_b = b_sum / in_count;
    let mean_in = (mean_r + mean_g + mean_b) / 3.0;
    if !mean_in.is_finite() || mean_in.abs() <= f64::from(MATCH_GAIN_MIN_LUMINANCE) {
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
    let mean_out = out_sum / out_count;
    let rel_threshold = 1e-6 * mean_in.abs();
    if !mean_out.is_finite() || mean_out.abs() <= rel_threshold {
        return false;
    }

    let gain = (mean_in / mean_out) as f32;
    if !gain.is_finite() {
        return false;
    }
    for v in output_rgb_nchw.iter_mut() {
        *v *= gain;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn match_gain_flips_negative_okeinla_output_to_positive_scale() {
        let qt = RAW_QUAD_TILE as usize;
        let q_hw = qt * qt;
        let st = RAW_SENSOR_TILE as usize;
        let s_hw = st * st;

        let mut input = vec![0.0f32; RAW_INPUT_CHANNELS * q_hw];
        let mut output = vec![0.0f32; RAW_OUTPUT_CHANNELS * s_hw];

        // Fill top-left 4x4 quads with R=0.10, G1=G2=0.20, B=0.15 => mean_in = 0.15
        for qy in 0..4 {
            for qx in 0..4 {
                let i = qy * qt + qx;
                input[i] = 0.10;
                input[q_hw + i] = 0.20;
                input[2 * q_hw + i] = 0.20;
                input[3 * q_hw + i] = 0.15;
            }
        }
        // Negative-signed large output matching okeinla behavior (-1500 * RGB)
        for y in 0..8 {
            for x in 0..8 {
                let i = y * st + x;
                output[i] = -150.0;
                output[s_hw + i] = -300.0;
                output[2 * s_hw + i] = -225.0;
            }
        }

        assert!(apply_match_gain(&input, &mut output, 4, 4));
        assert!((output[0] - 0.10).abs() < 1e-4, "got R={}", output[0]);
        assert!((output[s_hw] - 0.20).abs() < 1e-4, "got G={}", output[s_hw]);
        assert!(
            (output[2 * s_hw] - 0.15).abs() < 1e-4,
            "got B={}",
            output[2 * s_hw]
        );
    }

    #[test]
    fn match_gain_weights_rgb_equally_not_double_counting_green() {
        let qt = RAW_QUAD_TILE as usize;
        let q_hw = qt * qt;
        let st = RAW_SENSOR_TILE as usize;
        let s_hw = st * st;

        let mut input = vec![0.0f32; RAW_INPUT_CHANNELS * q_hw];
        let mut output = vec![1.0f32; RAW_OUTPUT_CHANNELS * s_hw];

        // Pure green tile: R=0, G1=G2=0.6, B=0 => equal RGB mean is 0.2, NOT 0.3
        for qy in 0..2 {
            for qx in 0..2 {
                let i = qy * qt + qx;
                input[q_hw + i] = 0.6;
                input[2 * q_hw + i] = 0.6;
            }
        }

        assert!(apply_match_gain(&input, &mut output, 2, 2));
        assert!((output[0] - 0.2).abs() < 1e-5, "got {}", output[0]);
    }

    #[test]
    fn match_gain_skips_zero_input_or_near_zero_output() {
        let qt = RAW_QUAD_TILE as usize;
        let q_hw = qt * qt;
        let st = RAW_SENSOR_TILE as usize;
        let s_hw = st * st;

        let zero_in = vec![0.0f32; RAW_INPUT_CHANNELS * q_hw];
        let mut out = vec![1.0f32; RAW_OUTPUT_CHANNELS * s_hw];
        assert!(!apply_match_gain(&zero_in, &mut out, 2, 2));

        let pos_in = vec![0.5f32; RAW_INPUT_CHANNELS * q_hw];
        let mut tiny_out = vec![1e-8f32; RAW_OUTPUT_CHANNELS * s_hw];
        assert!(!apply_match_gain(&pos_in, &mut tiny_out, 2, 2));
    }
}
