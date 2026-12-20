# ScreenSpot-Pro development pilot: local candidate recall (2026-12-20)

This is an offline diagnostic of the existing **review-only flat rectangle candidate inventory**, not a model or integrated system score. No cloud requests or input actions occurred. The 32 public benchmark screenshots are the already prepared Windows-only pilot (dataset revision 210e78d3844251110bff86c95835ebd37a6930fa, seed 20261220, 16 text and 16 icon cases). We checked source file hashes and dimensions against the prepared manifest. Candidate discovery received only image bytes and dimensions, never the target label or oracle.

Windows LAPTOP-MRNU23B2, repository checkout 1ac6efeb3324d9126add8d05e138a458caddbf74, existing target/x86_64-pc-windows-msvc/release/opendive.exe SHA-256 c4cd3542e31cde106b45c989e25b1b215e8c99db4f12adfa52e781d9749a1ad8. The binary predates the evidence-only commit; no same-revision rebuild was performed.

| Diagnostic | Accepted | Rejected | Candidate IoU >= .5 | Candidate center in target | Accepted collector p95 |
|---|---:|---:|---:|---:|---:|
| Fit 1920x1080 pixel count, preserve aspect | 7/32 | 25/32 | 0/32 (0/7 accepted) | 0/32 | 52.677 ms |
| Additional iterative resize until RGB Sub PNG <=320000 bytes | 32/32 | 0/32 | 0/32 | 0/32 | 56.537 ms |

The second cohort uses altered image sizes (all 32 resized) and is not native-resolution qualification. The first resized 30/32. The exact request limit is 438000 bytes including base64 JSON framing (src/adaptive.rs). The initial accidental invocation with a stale target/release binary did not support the CLI and was excluded entirely, not counted as a detector result. The current target-specific release did support it.

The exact-color connected-component detector requires complete rectangular boundaries and bounded dimensions. It was never a general GUI detector. Candidate generation cannot recover text/icon targets that are absent from its inventory; expensive Live calls cannot fix this reliably without another discovery path. These results support broader review-only candidate discovery (OCR/UIA/DOM where legitimately available, boundary/region proposals for visual-only interfaces), separate proposal recall measurement, disjoint tests and no change to the deterministic click authorization path. They do not justify weakening the frozen contract or setting Gemini Live as sole grounding provider.

The input preprocessing was an explicit diagnostic adaptation, not a production behavior change. Timings are subprocess collector wall times, excluding Python encoding and resizing. The JSONL files preserve the accepted boxes, projected reference geometry, failed requests and measured times. The reproduction script generalizes the two executed laptop invocations to accept paths. It requires the previously prepared hosted-data/manifest.json and files, Pillow, and the current OpenDive binary.

```powershell
python -B tools/benchmark_screenspot_candidate_recall.py PILOT_DIRECTORY OPENDIVE_EXE
python -B tools/benchmark_screenspot_candidate_recall.py PILOT_DIRECTORY OPENDIVE_EXE --budget-fit
```

The old candidate shape detector remains unchanged. No threshold, holdout, action validation, or qualification verdict was altered.
