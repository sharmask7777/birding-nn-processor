# GPUI Desktop App Smoke Checklist

Run the release build with:

```sh
./scripts/run-ui.sh
```

Verify each item on macOS before signing off on a UI release:

- [ ] **Finish happy path**: Select a 16-bit sRGB darktable TIFF, keep `faithful` preset, click Run, observe progress, queue `Succeeded` status, and updated After preview.
- [ ] **Stale output indicator**: After a successful Finish run, edit any form field (e.g. `detail_amount`) and confirm the output preview is labeled as previous settings / dirty.
- [ ] **Invalid Rescue / 4× gating**: Select `rescue` (or a 4× model) without checking the corresponding opt-in box; confirm Run is disabled with an inline error and no job is queued.
- [ ] **Cancel running job**: Start a Finish or Prepare job, cancel it mid-run, and confirm it transitions to `Cancelled — no output written` without altering any pre-existing output file.
- [ ] **Cancel queued job**: Enqueue two jobs, cancel the second while the first is still running, and confirm the second is skipped and marked `Cancelled`.
- [ ] **Sequential execution**: Enqueue two valid jobs and confirm the second does not enter `Running` until the first finishes.
- [ ] **Prepare real R7 CR3**: Select a full-RAW Canon EOS R7 `.CR3`, verify the honest "Open in darktable" card is shown (not a decode error), run Prepare, and open the resulting `<stem>.linear.dng` in darktable.
- [ ] **Missing models setup panel**: With an empty/missing model directory, confirm Prepare shows the setup panel with an import action and copyable CLI command rather than failing silently.
- [ ] **Provenance drawer**: Inspect a finished queue item's sidecar summary (workflow, model ID, execution provider, metadata preserved, warnings, elapsed time, AI-enhanced badge, no absolute paths).
- [ ] **Window close mid-job**: Close the window while a job is running and confirm the process exits promptly without hanging.
