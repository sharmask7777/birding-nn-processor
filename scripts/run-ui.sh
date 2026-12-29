#!/usr/bin/env bash
set -euo pipefail
exec cargo run --release -p bird-ui --bin birdproc-app "$@"
