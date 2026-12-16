# G5.8 decision — reject DTLN/Silero

[CI 49724268607](https://github.com/sampathkumar-co/Opendive/actions/runs/49724268607), 44379a52112058be31265e9f070864d4f6c478d7. All preflight tests and 360 cases completed. Original controls reproduced.

| Route | Timely stops | Timely ordinary | False pauses |
|---|---:|---:|---:|
| Sparse | 86 | 89 | 29 |
| DTLN/sparse | 65 | 93 | 1 |
| DTLN/Silero | 51 | 78 | 35 |
| Near-only raw RMS | 94 | 108 | 0 |
| Near-only raw Silero | 88 | 102 | 0 |
| Near-only DTLN/RMS | 78 | 105 | 0 |
| Near-only DTLN/Silero | 67 | 100 | 0 |

Denominators 120. DTLN/Silero had 22 early, 40 late and 7 missed stop detections; quiet timely 21/60, normal 30/60. Near-only raw RMS quiet/normal timely 39/55 and p95 480.6875 ms overall. These simulated controls indicate both weak-onset detection and processing loss; neither alone accounts for all failures. No candidate promoted, no held-out data used. CPU timings remain feasible (1250 synthetic hops, zero compute deadline misses, worst per-trial p95 .413089 ms). CI log verification, not independently reproduced raw artifacts.

Next a single frozen causal noise-relative energy diagnostic, with no threshold sweep. If it fails, retain the baseline and focus on source/label quality, physical timestamped capture and separately designed detector evaluation, rather than repeated parameter adjustment.
