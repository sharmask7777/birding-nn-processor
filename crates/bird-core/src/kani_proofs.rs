//! Bounded Kani model-checking harnesses for `bird-core`.

use crate::axis_spans;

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
