# Verification Matrix (Finish Workflow)

This matrix maps the core safety and correctness obligations (V1–V6) for the `finish` workflow to their formal Lean 4 theorems, bounded Kani model-checking harnesses, and property-based tests.

## Proof Boundary

- **No refinement proof**: There is no formal refinement proof linking the Lean 4 specification (`verification/lean/Birdproc/*.lean`) to the Rust implementation (`crates/bird-core`). The two are maintained in lockstep by review and matching tests.
- **Kani bounds**: Kani harnesses check bounded domains over the real Rust code (1D extents up to 12, 2D grids up to 6×6) to keep verification tractable. Unbounded arithmetic arguments live in Lean 4 (using `Nat` and `Rat`, without `mathlib`).
- **Out of proof scope**: Continuous `f32` mask blending / Gaussian feathering, ONNX neural network inference (including `okeinla` output), TIFF/JPEG/DNG codecs and encoding, darktable colour rendering, CoreML / GPU execution, and filesystem atomicity on non-POSIX media are verified by unit/integration tests and manual QA rather than formal proofs.

## V1–V6 Matrix

| ID | Obligation | Lean 4 Theorem(s) | Kani Harness (`crates/bird-core/src/kani_proofs.rs`) | Property / Unit Tests | Limitations |
|---|---|---|---|---|---|
| **V1** | Tile spans are in bounds, cover every pixel `[0, extent)`, and overlap at most 3× per axis (9× in 2D). | `Birdproc/Tiling.lean`: `axisSpans_inBounds`, `axisSpans_covers`, `axisSpans_maxCover_le_three`, `tileSpans_inBounds`, `tileSpans_cover` | `axis_spans_cover_bounded` | `crates/bird-core/tests/geometry.rs` (`proptest!`) | Kani is bounded (1D ≤ 12, 2D ≤ 6×6). |
| **V2** | Axis blend weights are strictly positive (`> 0`) for all tile positions and overlaps. | `Birdproc/Blend.lean`: `axisWeight_pos`, `axisWeights_pos` | `axis_weights_positive` | `crates/bird-core/src/blend.rs` (`proptest!`) | Unbounded positivity proved in Lean; Kani checks bounded slices. |
| **V3** | Normalized blend weights sum to `1` in exact rational arithmetic (`Rat`). | `Birdproc/Blend.lean`: `normalizedWeight_sum_eq_one` | — | `crates/bird-core/src/blend.rs` (unit + `proptest!`) | Exact `Rat` in Lean; Rust uses `u32` fixed-point accumulation with final rounding. |
| **V4** | Weight accumulator cannot overflow `u32` under worst-case 3×3 tile overlap and max overlap (`512`). | `Birdproc/Blend.lean`: `nat_weight_bound` | `weight_accumulator_no_overflow` | `crates/bird-core/src/blend.rs` | Kani checks bounded overlap parameters; Lean proves `9 * (512 + 1)^2 < 2^32`. |
| **V5** | Strict mode/model bijection, rescue requires `--allow-generative`, and 4× requires `--allow-4x`. | `Birdproc/Recipe.lean`: `mode_model_bijection`, `rescue_requires_opt_in`, `fourX_requires_opt_in` | `validate_policy_gates` (deferred in default CI when slow; run manually with `cargo kani -p bird-core --harness validate_policy_gates`) | `crates/bird-core/src/recipe.rs`, `crates/bird-cli` tests | Kani symbolic execution over full `FinishConfig` is slow; Lean covers all variants unconditionally. |
| **V6** | Validated crop stays within input dimensions, output dimensions match `crop * scale` with checked cap, and mask alpha is bounded by `strength`. | `Birdproc/Recipe.lean`: `validatedCrop_within`, `outputDims_eq`; `Birdproc/Blend.lean`: `maskAlpha_le_strength` | `crop_output_checked`, `mask_alpha_bounded` | `crates/bird-core/tests/geometry.rs`, `crates/bird-core/src/blend.rs` | Continuous `f32` mask feathering and blending are out of proof scope. |
| **P1** | Validated `PrepareConfig` has `output = linear-dng`, `keep_orientation = true`, and `overlap` a multiple of 16 in `16..=512`. | `Birdproc/Prepare.lean`: `prepareOutput_isLinearDng` | `prepare_overlap_valid` | `crates/bird-core/src/prepare.rs`, `crates/bird-pipeline/tests/prepare.rs` | Model output (`okeinla`), DNG encoding, and darktable rendering are tested, not proven. |
| **P2** | RGGB quad packing/unpacking indices stay in bounds for bounded quad coordinates. | — | `bayer_tile_indices_in_bounds` | `crates/bird-models/tests/raw_model.rs` | Kani checks bounded quad coordinates; full CR3 decode is fixture-gated. |

## Manual Evidence (Non-Formal)

- **Prepare colour gate** ([docs/qa/prepare-colour-gate.md](qa/prepare-colour-gate.md)): run via `scripts/qa_prepare_colour.sh` and `bird-qa` against user-supplied local fixtures (never committed): neutral grey-card R7 CR3 + 24-patch colour-chart R7 CR3. Current status: **PENDING REAL R7 FIXTURES**. DNG encoding, darktable colour rendering, and `okeinla` output are tested, not proven.

## Additional Safeguards (Non-Formal)

- **No `unsafe`**: `#![forbid(unsafe_code)]` across workspace crates.
- **No panics in non-test code**: Workspace Clippy lints forbid `unwrap`/`expect`/`panic!`.
- **Fuzzing**: `fuzz/fuzz_targets/finish_config.rs` fuzzes TOML parsing + `validate_finish_fields` / `validate_finish`, and `fuzz/fuzz_targets/prepare_config.rs` fuzzes TOML parsing + `validate_prepare` in the isolated workspace (`fuzz/Cargo.toml`).
- **CI**: `./scripts/ci.sh` runs `cargo fmt`, `cargo clippy`, `cargo test` (workspace + explicit `bird-raw`, `bird-dng`, `bird-qa`, `bird-pipeline`, `bird-cli`), `lake build`, fast Kani harnesses, optional `cargo fuzz`, `cargo deny`, and `cargo machete`.
