//! Seam-blending ramp weights and checked integer weight accumulation.

use crate::{CoreError, TileSpan};

/// Computes 1D triangular-ramp blend weights for a span of length `len`.
///
/// For position `i` in `0..len`, the weight is
/// `1 + min(i, len - 1 - i, overlap)`.
///
/// # Errors
///
/// Returns [`CoreError::ZeroDimension`] if `len == 0`,
/// [`CoreError::ArithmeticOverflow`] if any weight exceeds `u32::MAX`, or
/// [`CoreError::OutOfMemory`] if allocating the output buffer fails.
pub fn axis_weights(len: u32, overlap: u32) -> Result<Vec<u32>, CoreError> {
    if len == 0 {
        return Err(CoreError::ZeroDimension);
    }
    let _max_weight = overlap
        .checked_add(1)
        .ok_or(CoreError::ArithmeticOverflow)?;

    let len_usize = usize::try_from(len).map_err(|_| CoreError::ArithmeticOverflow)?;
    let mut weights = Vec::new();
    weights
        .try_reserve_exact(len_usize)
        .map_err(|_| CoreError::OutOfMemory)?;

    let last = len - 1;
    let overlap_u64 = u64::from(overlap);
    for i in 0..len {
        let from_end = last - i;
        let dist = u64::from(i.min(from_end)).min(overlap_u64);
        let w = dist.checked_add(1).ok_or(CoreError::ArithmeticOverflow)?;
        let w_u32 = u32::try_from(w).map_err(|_| CoreError::ArithmeticOverflow)?;
        weights.push(w_u32);
    }
    Ok(weights)
}

/// Computes the 2D blend weight for global pixel `(x, y)` inside `tile`.
///
/// The 2D weight is the product of the 1D x-axis and y-axis weights at the
/// pixel's offset within `tile`.
///
/// # Errors
///
/// Returns [`CoreError::ZeroDimension`] if `tile.width == 0` or `tile.height == 0`,
/// [`CoreError::InvalidConfig`] if `(x, y)` lies outside `tile`, or
/// [`CoreError::ArithmeticOverflow`] if the weight exceeds `u32::MAX`.
pub fn tile_weight(tile: &TileSpan, overlap: u32, x: u32, y: u32) -> Result<u32, CoreError> {
    if tile.width == 0 || tile.height == 0 {
        return Err(CoreError::ZeroDimension);
    }

    let x_end = u64::from(tile.x).checked_add(u64::from(tile.width));
    let y_end = u64::from(tile.y).checked_add(u64::from(tile.height));
    let (Some(x_end), Some(y_end)) = (x_end, y_end) else {
        return Err(CoreError::ArithmeticOverflow);
    };

    let x_u64 = u64::from(x);
    let y_u64 = u64::from(y);
    if x < tile.x || x_u64 >= x_end || y < tile.y || y_u64 >= y_end {
        return Err(CoreError::InvalidConfig(
            "position is outside tile bounds".to_owned(),
        ));
    }

    let dx = x - tile.x;
    let dy = y - tile.y;
    let overlap_u64 = u64::from(overlap);
    let wx = u64::from(dx.min((tile.width - 1) - dx))
        .min(overlap_u64)
        .checked_add(1)
        .ok_or(CoreError::ArithmeticOverflow)?;
    let wy = u64::from(dy.min((tile.height - 1) - dy))
        .min(overlap_u64)
        .checked_add(1)
        .ok_or(CoreError::ArithmeticOverflow)?;

    let product = wx.checked_mul(wy).ok_or(CoreError::ArithmeticOverflow)?;
    u32::try_from(product).map_err(|_| CoreError::ArithmeticOverflow)
}

/// Sums integer blend weights without overflow.
///
/// # Errors
///
/// Returns [`CoreError::ArithmeticOverflow`] if the sum exceeds `u32::MAX`.
pub fn checked_weight_sum(weights: &[u32]) -> Result<u32, CoreError> {
    let mut sum = 0u64;
    for &w in weights {
        sum = sum
            .checked_add(u64::from(w))
            .ok_or(CoreError::ArithmeticOverflow)?;
    }
    u32::try_from(sum).map_err(|_| CoreError::ArithmeticOverflow)
}

/// Discrete mask-alpha policy/preview helper mapping `(mask, strength)` to `0..=strength`.
///
/// Note: 16-bit Finish uses continuous `f32` weighting bounded by `strength / 100.0`
/// to avoid 101-level banding on smooth gradients.
#[must_use]
#[allow(clippy::cast_possible_truncation)]
pub fn mask_alpha(mask: u8, strength: u8) -> u8 {
    let s = strength.min(100);
    let prod = u32::from(mask).saturating_mul(u32::from(s));
    (prod.saturating_add(127) / 255) as u8
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn weights_ramp_and_floor_at_one() {
        assert_eq!(axis_weights(8, 2).unwrap(), vec![1, 2, 3, 3, 3, 3, 2, 1]);
    }

    #[test]
    fn shorter_than_overlap_stays_positive() {
        assert_eq!(axis_weights(3, 8).unwrap(), vec![1, 2, 1]);
    }

    #[test]
    fn max_u32_overlap_returns_error_not_overflow() {
        assert!(matches!(
            axis_weights(4, u32::MAX),
            Err(CoreError::ArithmeticOverflow)
        ));
    }

    #[test]
    fn zero_len_is_rejected() {
        assert_eq!(axis_weights(0, 4), Err(CoreError::ZeroDimension));
    }

    #[test]
    fn tile_weight_matches_axis_product() {
        let tile = TileSpan {
            x: 10,
            y: 20,
            width: 8,
            height: 6,
        };
        assert_eq!(tile_weight(&tile, 2, 10, 20).unwrap(), 1);
        assert_eq!(tile_weight(&tile, 2, 11, 21).unwrap(), 4);
        assert_eq!(tile_weight(&tile, 2, 13, 22).unwrap(), 9);
    }

    #[test]
    fn tile_weight_rejects_outside_position() {
        let tile = TileSpan {
            x: 10,
            y: 20,
            width: 8,
            height: 6,
        };
        assert!(matches!(
            tile_weight(&tile, 2, 9, 20),
            Err(CoreError::InvalidConfig(_))
        ));
        assert!(matches!(
            tile_weight(&tile, 2, 18, 20),
            Err(CoreError::InvalidConfig(_))
        ));
    }

    #[test]
    fn checked_weight_sum_handles_max_9_tiles() {
        let max_tile_weight = 513u32 * 513u32;
        let terms = [max_tile_weight; 9];
        assert_eq!(checked_weight_sum(&terms).unwrap(), 9 * max_tile_weight);
    }

    proptest! {
        #[test]
        fn proptest_axis_weights_positive_and_bounded(
            len in 1u32..=256,
            overlap in 0u32..=512,
        ) {
            let weights = axis_weights(len, overlap).unwrap();
            prop_assert_eq!(weights.len(), len as usize);
            let upper = overlap.saturating_add(1);
            for w in weights {
                prop_assert!(w >= 1);
                prop_assert!(w <= upper);
            }
        }
    }
}
