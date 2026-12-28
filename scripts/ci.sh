#!/usr/bin/env bash
set -euo pipefail

cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo +nightly miri test -p bird-core
(cd verification/lean && lake build)
cargo kani -p bird-core
if [ "${BIRDPROC_OFFLINE:-0}" = "1" ]; then
  cargo deny check --offline
else
  cargo deny check
fi
cargo machete
