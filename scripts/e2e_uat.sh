#!/usr/bin/env bash
set -euo pipefail

echo "=== 1. Font system check (catches invisible GPUI text) ==="
cargo build --release -p bird-ui -p bird-cli -p bird-qa
FONTS_OUT="$(./target/release/birdproc-app --check-fonts)"
echo "$FONTS_OUT"
case "$FONTS_OUT" in
  fonts_loaded=0|"") echo "FAIL: no fonts loaded" >&2; exit 1 ;;
esac

echo "=== 2. Workspace unit, integration & E2E tests ==="
cargo test --workspace

echo "=== 3. Real-model E2E batch + sidecar replay + skip-existing ==="
MODEL_DIR="${BIRDPROC_TEST_MODEL_DIR:-$HOME/Library/Application Support/Birdproc/models}"
if [ -d "$MODEL_DIR" ]; then
  BIRDPROC_TEST_MODEL_DIR="$MODEL_DIR" cargo test -p bird-cli --test e2e -- --ignored
else
  echo "SKIP: model dir not found at $MODEL_DIR"
fi

echo "=== 4. Live macOS window verification ==="
./target/release/birdproc-app > /tmp/birdproc_uat_out.txt 2> /tmp/birdproc_uat_err.txt &
PID=$!
sleep 2
trap 'kill "$PID" 2>/dev/null || true; wait "$PID" 2>/dev/null || true' EXIT
if ! kill -0 "$PID" 2>/dev/null; then
  echo "FAIL: birdproc-app exited early" >&2
  cat /tmp/birdproc_uat_out.txt /tmp/birdproc_uat_err.txt >&2
  exit 1
fi
WIN_INFO="$(swift -e '
import CoreGraphics
let pid = Int32(CommandLine.arguments[1])!
let list = CGWindowListCopyWindowInfo([.optionAll], kCGNullWindowID) as? [[String: Any]] ?? []
let onscreen = list.filter {
    ($0[kCGWindowOwnerPID as String] as? Int32) == pid &&
    ($0[kCGWindowLayer as String] as? Int ?? -1) == 0 &&
    ($0[kCGWindowIsOnscreen as String] as? Int ?? 0) == 1
}
if onscreen.isEmpty { exit(1) }
for w in onscreen {
    let id = w[kCGWindowNumber as String] ?? "?"
    let bounds = w[kCGWindowBounds as String] ?? "?"
    print("OK window id=\(id) bounds=\(bounds)")
}
' "$PID")"
echo "$WIN_INFO"
if [ -s /tmp/birdproc_uat_err.txt ]; then
  echo "WARN: stderr non-empty:"
  cat /tmp/birdproc_uat_err.txt
fi
echo "=== UAT PASSED ==="
