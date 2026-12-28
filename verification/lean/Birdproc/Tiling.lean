namespace Birdproc.Tiling

/-- Recursive helper matching `bird_core::geometry::axis_spans` when `extent > tile`. -/
def axisSpansAux (extent tile step start : Nat) (hstep : 0 < step) : List (Nat × Nat) :=
  if _h : start + tile < extent then
    (start, tile) :: axisSpansAux extent tile step (start + step) hstep
  else
    [(extent - tile, tile)]
termination_by extent - (start + tile)
decreasing_by omega

/-- 1D covering tile spans along an axis of length `extent`. -/
def axisSpans (extent tile overlap : Nat) : List (Nat × Nat) :=
  if extent ≤ tile then
    [(0, extent)]
  else if h : overlap < tile then
    axisSpansAux extent tile (tile - overlap) 0 (by omega)
  else
    []

/-- 2D row-major tile spans (`y` outer, `x` inner). -/
def tileSpans (width height tile overlap : Nat) : List (Nat × Nat × Nat × Nat) :=
  (axisSpans height tile overlap).flatMap fun ys =>
    (axisSpans width tile overlap).map fun xs =>
      (xs.1, ys.1, xs.2, ys.2)

private theorem axisSpansAux_inBounds {extent tile step start : Nat} (hstep : 0 < step)
    (ht : 0 < tile) (hle : tile ≤ extent) :
    ∀ s ∈ axisSpansAux extent tile step start hstep, 0 < s.2 ∧ s.1 + s.2 ≤ extent := by
  induction start using axisSpansAux.induct extent tile step hstep with
  | case1 start h ih =>
    intro s hs
    rw [axisSpansAux] at hs
    simp only [h, ↓reduceDIte, List.mem_cons] at hs
    rcases hs with rfl | hs
    · exact ⟨ht, by omega⟩
    · exact ih s hs
  | case2 start h =>
    intro s hs
    rw [axisSpansAux] at hs
    simp only [h, ↓reduceDIte, List.mem_singleton] at hs
    subst hs
    exact ⟨ht, by omega⟩

theorem axisSpans_inBounds {extent tile overlap : Nat}
    (_he : 0 < extent) (ht : 0 < tile) (ho : overlap < tile) :
    ∀ s ∈ axisSpans extent tile overlap, 0 < s.2 ∧ s.1 + s.2 ≤ extent := by
  unfold axisSpans
  by_cases hle : extent ≤ tile
  · simp [hle]
    omega
  · simp [hle, ho]
    exact fun a b hs => axisSpansAux_inBounds (step := tile - overlap) (start := 0) (by omega) ht (by omega) (a, b) hs

private theorem axisSpansAux_covers {extent tile step start p : Nat} (hstep : 0 < step)
    (hstep_le : step ≤ tile) (hle : tile ≤ extent) (hstart : start ≤ p) (hp : p < extent) :
    ∃ s ∈ axisSpansAux extent tile step start hstep, s.1 ≤ p ∧ p < s.1 + s.2 := by
  induction start using axisSpansAux.induct extent tile step hstep with
  | case1 start h ih =>
    by_cases hcov : p < start + tile
    · refine ⟨(start, tile), ?_, hstart, hcov⟩
      rw [axisSpansAux]
      simp only [h, ↓reduceDIte, List.mem_cons, true_or]
    · have ⟨s, hs, hs1, hs2⟩ := ih (by omega)
      refine ⟨s, ?_, hs1, hs2⟩
      rw [axisSpansAux]
      simp only [h, ↓reduceDIte, List.mem_cons, hs, or_true]
  | case2 start h =>
    refine ⟨(extent - tile, tile), ?_, by omega, by omega⟩
    rw [axisSpansAux]
    simp only [h, ↓reduceDIte, List.mem_singleton]

theorem axisSpans_covers {extent tile overlap : Nat}
    (_he : 0 < extent) (_ht : 0 < tile) (ho : overlap < tile) :
    ∀ p, p < extent → ∃ s ∈ axisSpans extent tile overlap,
      s.1 ≤ p ∧ p < s.1 + s.2 := by
  intro p hp
  unfold axisSpans
  by_cases hle : extent ≤ tile
  · refine ⟨(0, extent), ?_, Nat.zero_le p, by simpa using hp⟩
    simp [hle]
  · simp [hle, ho]
    have ⟨⟨a, b⟩, hs, h1, h2⟩ := axisSpansAux_covers (extent := extent) (tile := tile)
      (step := tile - overlap) (start := 0) (p := p) (by omega) (by omega) (by omega) (Nat.zero_le p) hp
    exact ⟨a, b, hs, h1, h2⟩

private theorem axisSpansAux_filter_le_one {extent tile step start p : Nat} (hstep : 0 < step)
    (hp : p < start) :
    ((axisSpansAux extent tile step start hstep).filter
      (fun s => decide (s.1 ≤ p ∧ p < s.1 + s.2))).length ≤ 1 := by
  induction start using axisSpansAux.induct extent tile step hstep with
  | case1 start h ih =>
    have hnot : ¬ (start ≤ p ∧ p < start + tile) := by omega
    rw [axisSpansAux]
    simp only [h, ↓reduceDIte, List.filter_cons, hnot, decide_false, Bool.false_eq_true, ↓reduceIte]
    exact ih (by omega)
  | case2 start h =>
    rw [axisSpansAux]
    simp only [h, ↓reduceDIte]
    exact Nat.le_trans (List.length_filter_le _ _) (by simp)

private theorem axisSpansAux_filter_le_two {extent tile step start p : Nat} (hstep : 0 < step)
    (hp : p < start + step) :
    ((axisSpansAux extent tile step start hstep).filter
      (fun s => decide (s.1 ≤ p ∧ p < s.1 + s.2))).length ≤ 2 := by
  rw [axisSpansAux]
  split
  · have htail := axisSpansAux_filter_le_one hstep (extent := extent) (tile := tile)
      (start := start + step) (p := p) (by omega)
    rw [List.filter_cons]
    split
    · simp only [List.length_cons]; omega
    · omega
  · exact Nat.le_trans (List.length_filter_le _ _) (by simp)

private theorem axisSpansAux_filter_le_three {extent tile step start p : Nat} (hstep : 0 < step)
    (h2 : tile ≤ 2 * step) :
    ((axisSpansAux extent tile step start hstep).filter
      (fun s => decide (s.1 ≤ p ∧ p < s.1 + s.2))).length ≤ 3 := by
  induction start using axisSpansAux.induct extent tile step hstep with
  | case1 start h ih =>
    rw [axisSpansAux]
    simp only [h, ↓reduceDIte]
    rw [List.filter_cons]
    by_cases h1 : p < start + 2 * step
    · have htail := axisSpansAux_filter_le_two hstep (extent := extent) (tile := tile)
        (start := start + step) (p := p) (by omega)
      split
      · simp only [List.length_cons]; omega
      · omega
    · have hnot : ¬ (start ≤ p ∧ p < start + tile) := by omega
      simp only [hnot, decide_false, Bool.false_eq_true, ↓reduceIte]
      exact ih
  | case2 start h =>
    rw [axisSpansAux]
    simp only [h, ↓reduceDIte]
    exact Nat.le_trans (List.length_filter_le _ _) (by simp)

theorem axisSpans_maxCover_le_three {extent tile overlap : Nat}
    (_he : 0 < extent) (ht : 0 < tile) (ho : 2 * overlap ≤ tile) :
    ∀ p, p < extent →
      ((axisSpans extent tile overlap).filter (fun s => decide (s.1 ≤ p ∧ p < s.1 + s.2))).length ≤ 3 := by
  intro p _hp
  unfold axisSpans
  by_cases hle : extent ≤ tile
  · simp only [hle, ↓reduceIte]
    exact Nat.le_trans (List.length_filter_le _ _) (by simp)
  · have hlt : overlap < tile := by omega
    simp only [hle, ↓reduceIte, hlt, ↓reduceDIte]
    exact axisSpansAux_filter_le_three (by omega) (by omega)

theorem tileSpans_inBounds {width height tile overlap : Nat}
    (hw : 0 < width) (hh : 0 < height) (ht : 0 < tile) (ho : overlap < tile) :
    ∀ s ∈ tileSpans width height tile overlap,
      0 < s.2.2.1 ∧ 0 < s.2.2.2 ∧ s.1 + s.2.2.1 ≤ width ∧ s.2.1 + s.2.2.2 ≤ height := by
  intro s hs
  simp only [tileSpans, List.mem_flatMap, List.mem_map] at hs
  rcases hs with ⟨ys, hys, xs, hxs, rfl⟩
  have ⟨hx_pos, hx_le⟩ := axisSpans_inBounds hw ht ho xs hxs
  have ⟨hy_pos, hy_le⟩ := axisSpans_inBounds hh ht ho ys hys
  exact ⟨hx_pos, hy_pos, hx_le, hy_le⟩

theorem tileSpans_cover {width height tile overlap : Nat}
    (hw : 0 < width) (hh : 0 < height) (ht : 0 < tile) (ho : overlap < tile) :
    ∀ x y, x < width → y < height →
      ∃ s ∈ tileSpans width height tile overlap,
        s.1 ≤ x ∧ x < s.1 + s.2.2.1 ∧ s.2.1 ≤ y ∧ y < s.2.1 + s.2.2.2 := by
  intro x y hx hy
  have ⟨xs, hxs, hx1, hx2⟩ := axisSpans_covers hw ht ho x hx
  have ⟨ys, hys, hy1, hy2⟩ := axisSpans_covers hh ht ho y hy
  refine ⟨(xs.1, ys.1, xs.2, ys.2), ?_, hx1, hx2, hy1, hy2⟩
  simp only [tileSpans, List.mem_flatMap, List.mem_map]
  exact ⟨ys, hys, xs, hxs, rfl⟩

end Birdproc.Tiling
