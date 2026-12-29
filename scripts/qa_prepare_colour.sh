#!/usr/bin/env bash
set -euo pipefail

# Pure-Rust Prepare colour-gate runner (no Python).
# Usage:
#   scripts/qa_prepare_colour.sh <INPUT.CR3> [PATCHES.json]
# Env:
#   DARKTABLE_CLI=/Applications/darktable.app/Contents/MacOS/darktable-cli
#   BIRDPROC_MODEL_DIR="$HOME/Library/Application Support/Birdproc/models"

if [[ $# -lt 1 ]]; then
  echo "usage: $0 <INPUT.CR3> [PATCHES.json]" >&2
  exit 2
fi

INPUT_CR3="$1"
PATCHES_JSON="${2:-}"
DARKTABLE_CLI="${DARKTABLE_CLI:-/Applications/darktable.app/Contents/MacOS/darktable-cli}"

if [[ ! -f "$INPUT_CR3" ]]; then
  echo "error: input CR3 not found: $INPUT_CR3" >&2
  exit 2
fi

if [[ ! -x "$DARKTABLE_CLI" ]]; then
  echo "error: darktable-cli not found or not executable: $DARKTABLE_CLI" >&2
  exit 2
fi

WORKDIR="$(mktemp -d)"
trap 'rm -rf "$WORKDIR"' EXIT

DT_CONFIGDIR="$WORKDIR/dt-config"
OUT_DIR="$WORKDIR/prepare-out"
REF_TIF="$WORKDIR/ref.tif"
TEST_TIF="$WORKDIR/prepared.tif"
mkdir -p "$DT_CONFIGDIR" "$OUT_DIR"

echo "==> Rendering reference CR3 via darktable-cli (isolated configdir)"
"$DARKTABLE_CLI" "$INPUT_CR3" "$REF_TIF" \
  --core --configdir "$DT_CONFIGDIR"

echo "==> Running birdproc prepare"
PREPARE_ARGS=(prepare --input "$INPUT_CR3" --output-dir "$OUT_DIR")
if [[ -n "${BIRDPROC_MODEL_DIR:-}" ]]; then
  PREPARE_ARGS+=(--model-dir "$BIRDPROC_MODEL_DIR")
fi
cargo run -p bird-cli -- "${PREPARE_ARGS[@]}"

STEM="$(basename "${INPUT_CR3%.*}")"
PREPARED_DNG="$OUT_DIR/${STEM}.linear.dng"

echo "==> Rendering prepared linear DNG via darktable-cli (isolated configdir)"
"$DARKTABLE_CLI" "$PREPARED_DNG" "$TEST_TIF" \
  --core --configdir "$DT_CONFIGDIR"

echo "==> Running pure-Rust bird-qa colour gate"
QA_ARGS=(--ref "$REF_TIF" --test "$TEST_TIF")
if [[ -n "$PATCHES_JSON" ]]; then
  QA_ARGS+=(--patches "$PATCHES_JSON")
fi
cargo run -p bird-qa -- "${QA_ARGS[@]}"
