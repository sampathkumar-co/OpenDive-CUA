# G5.9 rejected; stop acoustic detector cycling

[CI 49725758302](https://github.com/sampathkumar-co/Opendive/actions/runs/49725758302) at 81e015101009ee0a34be5c219d0b6a604af594ac. All preflights and 360 cases completed. Baseline controls reproduced.

| Arm | Timely stops | Timely ordinary | False pauses |
|---|---:|---:|---:|
| Sparse | 86 | 89 | 29 |
| Near raw RMS | 94 | 108 | 0 |
| Near raw adaptive | 105 | 112 | 0 |
| Near DTLN adaptive | 2 | 0 | 120 |
| DTLN adaptive with playback | 1 | 2 | 120 |
| Raw adaptive with playback | 14 | 16 | 120 |

All denominators 120; near raw adaptive p95 574.5 ms; neural adaptive 119 early stops, no finite p95. Reject candidate. Startup effects are a plausible explanation, not independently identified cause. No new holdout. No more tuning on retired clips. Move to actual bounded streaming integration and qualification prerequisites, not promotion of failed acoustic detector.
