//! Pure RGGB quad packing and periodic mirror-reflection index helpers.

/// Periodic triangle-wave reflection index matching `mirror_cropped` padding.
///
/// For `len == 0` or `len == 1`, returns `0`. Otherwise folds `i` into
/// `[0, len)` with period `2 * len` so arbitrary `pad > len` never underflows.
#[must_use]
pub const fn mirror_index(i: usize, len: usize) -> usize {
    if len <= 1 {
        return 0;
    }
    let period = len.saturating_mul(2);
    let r = i % period;
    if r < len { r } else { period - 1 - r }
}

/// Linear index of a sensor sample for quad coordinate `(qx, qy)` and RGGB plane `0..4`.
///
/// Plane order is `0 = R (0,0)`, `1 = G1 (1,0)`, `2 = G2 (0,1)`, `3 = B (1,1)`.
#[must_use]
pub const fn quad_to_sensor_index(qx: usize, qy: usize, plane: usize, sensor_w: usize) -> usize {
    let sy = 2 * qy + (plane / 2);
    let sx = 2 * qx + (plane % 2);
    sy * sensor_w + sx
}

/// Linear NCHW index for `(plane, ty, tx)` inside a `tile_quads × tile_quads` quad tensor.
#[must_use]
pub const fn quad_nchw_index(plane: usize, ty: usize, tx: usize, tile_quads: usize) -> usize {
    plane * tile_quads * tile_quads + ty * tile_quads + tx
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mirror_index_single_element_is_always_zero() {
        for i in 0..10 {
            assert_eq!(mirror_index(i, 1), 0);
        }
    }

    #[test]
    fn mirror_index_folds_periodically_past_length() {
        // len = 4 -> period = 8: 0,1,2,3, 3,2,1,0, 0,1,2,3
        let expected = [0, 1, 2, 3, 3, 2, 1, 0, 0, 1, 2, 3];
        for (i, &e) in expected.iter().enumerate() {
            assert_eq!(mirror_index(i, 4), e, "i={i}");
        }
    }

    #[test]
    fn quad_to_sensor_index_matches_rggb_layout() {
        // 4x4 sensor image (2x2 quads)
        assert_eq!(quad_to_sensor_index(0, 0, 0, 4), 0); // R
        assert_eq!(quad_to_sensor_index(0, 0, 1, 4), 1); // G1
        assert_eq!(quad_to_sensor_index(0, 0, 2, 4), 4); // G2
        assert_eq!(quad_to_sensor_index(0, 0, 3, 4), 5); // B
        assert_eq!(quad_to_sensor_index(1, 1, 3, 4), 15);
    }
}
