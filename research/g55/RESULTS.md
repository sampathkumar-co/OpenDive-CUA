# G5.5 decision — rejected for promotion

Source 36120159006e3ff02891c121bad1d75b328700d3; [CI replay](https://github.com/sampathkumar-co/Opendive/actions/runs/49718492375). Log summary inspected; 360 paired recordings completed, native tests 2/2 and cascade tests 3/3. No independent holdout or live audio.

| Route | Timely stops | Timely ordinary | False pauses | Early stops | Late stops | Missed stops |
|---|---:|---:|---:|---:|---:|---:|
| Sparse | 86 | 89 | 29 | 16 | 17 | 1 |
| WebRTC/RMS | 63 | 86 | 13 | 0 | 41 | 16 |
| WebRTC/sparse | 62 | 86 | 1 | 0 | 36 | 22 |

All denominators 120. No finite overall stop p95. Cascade false pauses simple/dense 1/0, timely quiet/normal stops 27/35. WebRTC alone 28/35 timely quiet/normal stops. The loss of timely stop detections already occurs before the cascade. Keep original sparse baseline. Raw artifacts remain attached to CI; this summary does not claim independent artifact reproduction.

[Windows CI](https://github.com/sampathkumar-co/Opendive/actions/runs/49718492244): both helpers compiled, 7 predicates and 5 Rust voice tests passed. Pending approval p95 31.176 ms (100/100); active parser-to-worker shutdown 12.601 ms idle and 26.290 ms under load (50 trials each; no delayed sentinel writes). No physical capture or full-duplex speech measured. 
