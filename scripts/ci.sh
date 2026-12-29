#!/usr/bin/env bash
set -euo pipefail

cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo test -p bird-raw -p bird-dng -p bird-qa -p bird-pipeline -p bird-cli

# Static guards using POSIX ERE (portable across macOS BSD grep and GNU grep)
if grep -rnE '(^|[^A-Za-z0-9_])unsafe([^A-Za-z0-9_]|$)' crates/; then
  echo "error: found 'unsafe' token under crates/" >&2
  exit 1
fi
if grep -rnE '(^|[^A-Za-z0-9_])sorry([^A-Za-z0-9_]|$)' verification/lean/Birdproc/ verification/lean/Birdproc.lean; then
  echo "error: found 'sorry' token under verification/lean/" >&2
  exit 1
fi

cargo build --release -p bird-ui --bin birdproc-app
./target/release/birdproc-app --check-fonts

MIRIFLAGS="-Zmiri-disable-isolation" PROPTEST_CASES=32 MIRIFLAGS="-Zmiri-disable-isolation" cargo +nightly miri test -p bird-core
(cd verification/lean && lake build)

# Run all 7 fast Kani harnesses; validate_policy_gates is deferred due to solver runtime
# (run manually: cargo kani -p bird-core --harness validate_policy_gates).
cargo kani -p bird-core \
  --harness axis_spans_cover_bounded \
  --harness axis_weights_positive \
  --harness weight_accumulator_no_overflow \
  --harness crop_output_checked \
  --harness mask_alpha_bounded \
  --harness bayer_tile_indices_in_bounds \
  --harness prepare_overlap_valid

if command -v cargo-fuzz >/dev/null 2>&1; then
  cargo +nightly fuzz run finish_config -- -runs=1000
fi
if [ "${BIRDPROC_OFFLINE:-0}" = "1" ]; then
  cargo deny check --offline
else
  cargo deny check
fi
cargo machete
