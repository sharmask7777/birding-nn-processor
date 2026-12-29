#!/usr/bin/env bash
set -euo pipefail

cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo test -p bird-raw -p bird-dng -p bird-qa -p bird-pipeline -p bird-cli
cargo +nightly miri test -p bird-core
(cd verification/lean && lake build)
# Run fast Kani harnesses in default CI; validate_policy_gates is deferred due to solver runtime
# (run manually: cargo kani -p bird-core --harness validate_policy_gates).
cargo kani -p bird-core \
  --harness axis_spans_cover_bounded \
  --harness axis_weights_positive \
  --harness weight_accumulator_no_overflow \
  --harness crop_output_checked \
  --harness mask_alpha_bounded
if command -v cargo-fuzz >/dev/null 2>&1; then
  cargo +nightly fuzz run finish_config -- -runs=1000
fi
if [ "${BIRDPROC_OFFLINE:-0}" = "1" ]; then
  cargo deny check --offline
else
  cargo deny check
fi
cargo machete
