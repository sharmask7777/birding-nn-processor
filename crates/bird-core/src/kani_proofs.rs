//! Bounded Kani model-checking harnesses for `bird-core`.

use crate::{axis_spans, axis_weights, checked_weight_sum};

#[kani::proof]
#[kani::unwind(16)]
fn axis_spans_cover_bounded() {
    let extent: u32 = kani::any();
    let tile: u32 = kani::any();
    let overlap: u32 = kani::any();
    let p: u32 = kani::any();
    kani::assume((1..=12).contains(&extent));
    kani::assume((1..=6).contains(&tile));
    kani::assume(overlap < tile);
    kani::assume(p < extent);

    let Ok(spans) = axis_spans(extent, tile, overlap) else {
        kani::assert(false, "valid inputs must produce spans");
        return;
    };

    let mut covered = false;
    let mut i = 0usize;
    while i < spans.len() {
        let s = spans[i];
        assert!(s.len > 0 && s.start + s.len <= extent);
        if s.start <= p && p < s.start + s.len {
            covered = true;
        }
        i += 1;
    }
    assert!(covered);
}

#[kani::proof]
#[kani::unwind(8)]
fn axis_weights_positive() {
    let len: u32 = kani::any();
    let overlap: u32 = kani::any();
    let i: u32 = kani::any();
    kani::assume((1..=6).contains(&len));
    kani::assume(overlap <= 8);
    kani::assume(i < len);

    let Ok(weights) = axis_weights(len, overlap) else {
        kani::assert(false, "valid inputs must produce weights");
        return;
    };
    assert!(weights.len() == len as usize);
    assert!(weights[i as usize] >= 1);
}

#[kani::proof]
#[kani::unwind(10)]
fn weight_accumulator_no_overflow() {
    const MAX_WEIGHT: u32 = 513 * 513;
    let mut terms = [0u32; 9];
    let mut i = 0usize;
    while i < terms.len() {
        let w: u32 = kani::any();
        kani::assume(w <= MAX_WEIGHT);
        terms[i] = w;
        i += 1;
    }
    let Ok(sum) = checked_weight_sum(&terms) else {
        kani::assert(false, "9 bounded tile weights must not overflow u32");
        return;
    };
    assert!(sum <= 9 * MAX_WEIGHT);
}
