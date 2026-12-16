# G5.6 decision — reject both linear routes

[Completed CI](https://github.com/sampathkumar-co/Opendive/actions/runs/49721171972) at 43efa81d8aae3eb1cc5941bd971f48d7cf605c69. Source patch tests 3/3, original native tests 2/2, linear tap tests 2/2. All 360 paired cases completed and original controls reproduced.

| Route | Timely stop | Timely ordinary | False pause | Early stop | Late stop | Missed stop |
|---|---:|---:|---:|---:|---:|---:|
| Sparse | 86 | 89 | 29 | 16 | 17 | 1 |
| WebRTC RMS | 63 | 86 | 13 | 0 | 41 | 16 |
| Cascade | 62 | 86 | 1 | 0 | 36 | 22 |
| Linear RMS | 22 | 15 | 120 | 95 | 3 | 0 |
| Linear sparse | 55 | 50 | 83 | 55 | 10 | 0 |

Each denominator is 120. No finite overall stop p95 for any route. Linear sparse quiet/normal timely 23/32; simple/dense false pauses 25/58. The intermediate tap fails the predeclared comparison. Retain sparse baseline; no production change. This is from CI logs, not independent raw-artifact replication. Move to pretrained neural AEC, no more threshold tuning on this dataset.
