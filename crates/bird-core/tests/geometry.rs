//! Integration tests for `bird-core` geometry, tile spans, image buffers, and cancellation.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use bird_core::{
    AxisSpan, CancelToken, CoreError, FloatImage, ImageDims, MAX_OUTPUT_PIXELS, MAX_SOURCE_PIXELS,
    TileSpan, axis_spans, tile_spans,
};
use proptest::prelude::*;

#[test]
fn spans_extra_overlap_at_edge() {
    assert_eq!(
        axis_spans(100, 40, 8).unwrap(),
        vec![
            AxisSpan { start: 0, len: 40 },
            AxisSpan { start: 32, len: 40 },
            AxisSpan { start: 60, len: 40 },
        ]
    );
}

#[test]
fn spans_exact_multiple_adds_edge_span() {
    assert_eq!(
        axis_spans(100, 50, 10).unwrap(),
        vec![
            AxisSpan { start: 0, len: 50 },
            AxisSpan { start: 40, len: 50 },
            AxisSpan { start: 50, len: 50 },
        ]
    );
}

#[test]
fn spans_allow_three_overlapping_1d_spans_at_half_tile() {
    // 61..=79 lies in [40,80), [60,100), and [61,101)
    let spans = axis_spans(101, 40, 20).unwrap();
    assert_eq!(
        spans
            .iter()
            .filter(|s| s.start <= 61 && 61 < s.start + s.len)
            .count(),
        3
    );
}

#[test]
fn image_smaller_than_tile_is_one_span() {
    assert_eq!(
        axis_spans(30, 64, 8).unwrap(),
        vec![AxisSpan { start: 0, len: 30 }]
    );
}

#[test]
fn axis_spans_rejects_invalid_inputs() {
    assert_eq!(axis_spans(0, 64, 8), Err(CoreError::ZeroDimension));
    assert_eq!(axis_spans(100, 0, 0), Err(CoreError::InvalidTile));
    assert_eq!(axis_spans(100, 32, 32), Err(CoreError::InvalidOverlap));
    assert_eq!(axis_spans(100, 32, 40), Err(CoreError::InvalidOverlap));
}

#[test]
fn tile_spans_are_row_major() {
    let dims = ImageDims::new(100, 80).unwrap();
    let tiles = tile_spans(dims, 60, 10).unwrap();
    assert_eq!(
        tiles,
        vec![
            TileSpan {
                x: 0,
                y: 0,
                width: 60,
                height: 60,
            },
            TileSpan {
                x: 40,
                y: 0,
                width: 60,
                height: 60,
            },
            TileSpan {
                x: 0,
                y: 20,
                width: 60,
                height: 60,
            },
            TileSpan {
                x: 40,
                y: 20,
                width: 60,
                height: 60,
            },
        ]
    );
}

#[test]
fn image_dims_and_budgets() {
    assert_eq!(ImageDims::new(0, 10), Err(CoreError::ZeroDimension));
    assert_eq!(ImageDims::new(10, 0), Err(CoreError::ZeroDimension));
    let dims = ImageDims::new(1000, 2000).unwrap();
    assert_eq!(dims.width(), 1000);
    assert_eq!(dims.height(), 2000);
    assert_eq!(dims.pixel_count(), 2_000_000);
    assert_eq!(MAX_SOURCE_PIXELS, 50_000_000);
    assert_eq!(MAX_OUTPUT_PIXELS, 100_000_000);
}

#[test]
fn float_image_filled_exact_len() {
    let dims = ImageDims::new(4, 3).unwrap();
    let img = FloatImage::filled(dims, [0.25, 0.5, 0.75]).unwrap();
    assert_eq!(img.dims, dims);
    assert_eq!(img.data.len(), 3 * 12);
    assert_eq!(&img.data[0..3], &[0.25, 0.5, 0.75]);
    assert_eq!(&img.data[33..36], &[0.25, 0.5, 0.75]);
}

#[test]
fn cancel_token_clone_observes_cancel() {
    let token = CancelToken::new();
    let clone = token.clone();
    assert!(!token.is_cancelled());
    assert!(!clone.is_cancelled());
    token.cancel();
    assert!(token.is_cancelled());
    assert!(clone.is_cancelled());
}

proptest! {
    #[test]
    fn prop_axis_spans_cover_and_in_bounds(
        (extent, tile, overlap) in (1u32..=500, 1u32..=128)
            .prop_flat_map(|(e, t)| (Just(e), Just(t), 0u32..t))
    ) {
        let spans = axis_spans(extent, tile, overlap).unwrap();
        prop_assert!(!spans.is_empty());

        for s in &spans {
            prop_assert!(s.len > 0);
            prop_assert!(u64::from(s.start) + u64::from(s.len) <= u64::from(extent));
        }

        for p in 0..extent {
            let count = spans
                .iter()
                .filter(|s| s.start <= p && p < s.start + s.len)
                .count();
            prop_assert!(count >= 1, "pixel {p} not covered for extent={extent} tile={tile} overlap={overlap}");
            if 2 * u64::from(overlap) <= u64::from(tile) {
                prop_assert!(
                    count <= 3,
                    "pixel {p} covered by {count} spans (>3) for extent={extent} tile={tile} overlap={overlap}"
                );
            }
        }
    }
}
