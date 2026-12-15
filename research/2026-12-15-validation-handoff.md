# Validation handoff — 2026-12-15

Source revision: 4f30f50a84af0c8c112ed13e4c3f65a3eeffecc6

CI run 49488558099: Linux and Windows test jobs succeeded. G0 qualifier failed on the Windows lockfile SHA-256 comparison (job 152350271556). Chimtu reported reproducing the Windows digest by converting the Linux file to CRLF. This is not a Rust compilation failure.

## Chimtu-reported observations (summary supplied by user; raw independent cloud logs not inspected here)

- Cloud offline release builds passed. Each Rust configuration: 44 passed, 4 failed due to unavailable Landlock. Python: 12 passed.
- 100 local approval cancellation trials: p95 21.59 ms first prompt and 25.07 ms second prompt; no canceled action dispatched.
- Approval timeout 120.011 s; waiting CLI approximately 2.0 MiB RSS, 0.27% of one CPU over 15 seconds.
- 50 concurrent create pairs: exactly one correct file per pair; 80 reads under concurrent replacement and sibling-directory renames returned expected content. No unexpected changes in monitored fixtures.
- These observations do not qualify hostile parent-directory races, Windows isolation, active-dispatch cancellation, or independent review.

## Corrective action

Pin Cargo.lock checkout to LF on every platform. Compare raw bytes against the committed Git blob before builds and verify the same digest and clean tracked worktree afterward. Retain exact raw-byte comparisons in G0 qualification. Do not normalize away mismatches or reuse old-revision evidence. Re-run both platform jobs on the new revision. No acceptance threshold change.

G0 and G1 remain unqualified until applicable requirements are met.
