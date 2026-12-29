#!/usr/bin/env bash
set -euo pipefail
exec cargo run -p bird-ui --bin birdproc-app "$@"
