# Birdproc

Local, deterministic bird-photography **Finish** workflow (super-resolution + optional masked detail finishing) written in Rust with formal verification in Lean 4 and bounded model checking in Kani.

## Prerequisites

- Rust toolchain `1.100.0` with `rustfmt` and `clippy` (pinned via `rust-toolchain.toml`)
- Rust `nightly` toolchain with `miri` component (`rustup toolchain install nightly --component miri`)
- `cargo-deny` (`cargo install --locked cargo-deny`)
- `cargo-machete` (`cargo install --locked cargo-machete`)
- Lean 4 `v4.37.1` (for formal verification in `verification/lean`)
- Kani `0.68.0` (for bounded model checking of `bird-core`)
- Optional: `cargo-fuzz` for running `fuzz/fuzz_targets/finish_config.rs`

## Supported Inputs & darktable Export Settings

- **Inputs**: 16-bit sRGB TIFF crops (exported from darktable).
- **Recommended darktable export**:
  - File format: `TIFF (8/16/32-bit)`, bit depth `16-bit`
  - Compression: `uncompressed` (or `deflate` when supported)
  - Output color profile: `sRGB (web-safe)`
  - Style/intent: preserve your final tonal edits; Birdproc Finish does not perform RAW demosaicing.
- **Optional mask**: grayscale PNG or TIFF matching input dimensions.
- **Output formats**: `tiff16` (`.tif`/`.tiff`) or `jpeg` (`.jpg`/`.jpeg`). Output extension must match `--format`.

## Model Import & Verification

Models are pinned by SHA-256 and never downloaded at runtime.

```sh
# Import verified ONNX models from an existing local directory
cargo run -p bird-cli -- models import --from "$HOME/.local/share/darktable/models"

# Inspect installed / missing / mismatched status
cargo run -p bird-cli -- models list

# Verify hashes for the Finish workflow (or a specific --model <ID>)
cargo run -p bird-cli -- models verify --workflow finish
```

Model directory resolution order: `--model-dir` > `BIRDPROC_MODEL_DIR` > `<data-dir>/models`.

For offline ONNX Runtime loading, set `ORT_DYLIB_PATH` to a local `libonnxruntime.dylib`.

## Prepare Workflow (RAW CR3 → Linear DNG)

`birdproc prepare` decodes full-RAW **Canon EOS R7 `.CR3`** files, applies the sensor active-area crop, normalizes to RGGB, runs the pinned `okeinla` (`bayer_v1`) Bayer denoise/demosaic model, and writes an uncompressed 16-bit linear DNG with DNG 1.4 colour tags (`ColorMatrix1/2`, `AsShotNeutral`, `CalibrationIlluminant1/2`) preserved in linear camera RGB.

- **C-RAW rejection**: Canon C-RAW files are rejected with exit code `4` and an explicit error. Non-R7 cameras are rejected in v1.
- **File naming**: Writes `<input-stem>.linear.dng` and `<input-stem>.linear.dng.birdproc.json` in `--output-dir`.
- **Sidecar fields**: `workflow = "prepare"`, `model`, input/output SHA-256 hashes, sanitized `resolved_config`, `execution_provider`, `warnings`, `elapsed_ms`, and `ai_enhanced = true`.
- **darktable import checklist**:
  - Leave **raw denoise** off.
  - Leave **RGB denoise** off.
  - **Demosaic** is automatically absent/skipped for `LinearRaw` DNGs.
- **Colour gate status**: **PENDING REAL R7 FIXTURES** (tracked in [docs/qa/prepare-colour-gate.md](docs/qa/prepare-colour-gate.md); run via `scripts/qa_prepare_colour.sh` and `bird-qa`).
- **Deferred metadata**: Lens EXIF SubIFD and embedded preview SubIFD are deferred until after colour-gate sign-off.

## Presets & Finish CLI

Built-in presets:

- `faithful` (default): `swinir_x2`, strict non-generative mode.
- `rescue`: `bsrgan_x2`, requires `--allow-generative`.

User presets can be placed in `<data-dir>/presets/finish`.

```sh
birdproc models import [--from <DIR>] [--model <ID>] [--model-dir <DIR>]
birdproc models list [--model-dir <DIR>] [--json]
birdproc models verify [--workflow finish|prepare | --model <ID>] [--model-dir <DIR>]
birdproc presets list [--workflow finish|prepare] [--json]
birdproc presets show <NAME> [--workflow finish|prepare] [--json]
birdproc doctor [--model-dir <DIR>] [--json]
birdproc prepare --input <CR3>... --output-dir <DIR>
                 [--preset r7-natural|<USER_PRESET>] [--preset-file <TOML>] [--from-sidecar <JSON>]
                 [--overlap <N>] [--overwrite] [--skip-existing] [--dry-run]
                 [--model-dir <DIR>] [--ep auto|coreml|cpu] [--json]
birdproc finish --input <TIFF>... [--output <TIFF|JPG> | --output-dir <DIR>]
                [--preset faithful|rescue|<USER_PRESET>]
                [--preset-file <TOML>] [--from-sidecar <JSON>] [--model <ID>] [--overlap <N>]
                [--detail-amount <N>] [--detail-radius <PX>] [--detail-threshold <N>]
                [--mask <PNG|TIFF>] [--mask-strength <N>] [--mask-feather <PX>]
                [--crop <x,y,w,h>] [--format tiff16|jpeg] [--compression none|deflate] [--jpeg-quality <N>]
                [--allow-generative] [--allow-4x] [--overwrite] [--skip-existing] [--dry-run]
                [--ep auto|coreml|cpu] [--model-dir <DIR>] [--json]
```

### Exit Codes

| Code | Meaning |
|---|---|
| `0` | Success |
| `2` | Usage, config, policy, or path-guard error (`OutputExists`, `SameInputOutput`, extension mismatch) |
| `3` | Model missing, SHA-256 mismatch, or ONNX runtime failure |
| `4` | I/O, pipeline, filesystem, or sidecar commit error |
| `5` | Cancelled |
| `6` | Not implemented |

## Safety Defaults

- Never overwrites an existing output unless `--overwrite` is passed.
- Refuses when input and output resolve to the same file/inode.
- Writes outputs and sidecars atomically (`.birdproc.json` sidecar strips absolute mask paths to basename only).
- **exFAT caveat**: Some exFAT mounts do not support POSIX no-clobber rename semantics; `preflight_output` checks this before loading a model or reading full pixels.
- `--from-sidecar` never restores opt-in flags (`--allow-generative`, `--allow-4x`, `--overwrite`).
- `--dry-run` validates and prints resolved dimensions/tile counts/warnings without loading a model or writing files.

## Verification & Proof Boundary

See [docs/verification-matrix.md](docs/verification-matrix.md) for the V1–V6 mapping across Lean 4 theorems, Kani harnesses, and property tests.

Key boundaries:

- No formal refinement proof between Lean 4 and Rust.
- Kani proofs are bounded (1D ≤ 12, 2D ≤ 6×6); `validate_policy_gates` is deferred in default CI due to solver runtime.
- Continuous `f32` mask blending, neural inference, codecs, GPU/CoreML execution, and non-POSIX filesystems are out of proof scope.

## Checks

```sh
./scripts/ci.sh
```

## Known Limitations

- Prepare colour gate is pending sign-off on real Canon EOS R7 grey-card and 24-patch colour-chart fixtures.
- No GPUI desktop interface yet (Plan 03).
- BSRGAN (`rescue`) is not SOTA diffusion and cannot repair missed focus.
