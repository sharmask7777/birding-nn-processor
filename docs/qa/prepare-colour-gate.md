# Prepare Workflow Colour Gate

Status: **PENDING REAL R7 FIXTURES**

This document records manual sign-off for the Canon EOS R7 `birdproc prepare` colour gate.
User-supplied RAW fixtures are never committed to the repository.

## Acceptance Criteria

Run via `scripts/qa_prepare_colour.sh`:

1. Equal output dimensions after orientation (`dimensions_match == true`).
2. Neutral grey-card channel ratio drift ≤ `3.0%`.
3. Additional highlight-clipped pixel percentage ≤ `0.1%`.
4. 24-patch colour-chart CIEDE2000: mean ≤ `2.0`, max ≤ `5.0`.

## Sign-off Log

| Date | Fixture Set (local name only) | Grey Drift % | Clipping Delta % | ΔE2000 Mean | ΔE2000 Max | Result | Reviewer |
|------|-------------------------------|--------------|------------------|-------------|------------|--------|----------|
| _TBD_ | _grey-card + 24-patch R7 CR3_ | _TBD_ | _TBD_ | _TBD_ | _TBD_ | _PENDING_ | _TBD_ |
