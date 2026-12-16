# G5.7 rejected for production, CPU feasibility established

[Run 49722986937](https://github.com/sampathkumar-co/Opendive/actions/runs/49722986937) and [timing rerun 49723394503](https://github.com/sampathkumar-co/Opendive/actions/runs/49723394503) produced identical aggregate counts on 360 retired recordings.

| Arm | Timely stop | Timely ordinary | False pause | Early stop | Late stop | Missed stop |
|---|---:|---:|---:|---:|---:|---:|
| Sparse | 86 | 89 | 29 | 16 | 17 | 1 |
| DTLN/RMS | 59 | 89 | 9 | 8 | 34 | 19 |
| DTLN/sparse | 65 | 93 | 1 | 0 | 35 | 20 |

Denominators 120; no finite overall stop p95. DTLN/sparse quiet timely 22/60 versus normal 43/60, quiet misses 18 versus normal 2. It improves the WebRTC/sparse cascade on timely stop and ordinary detection, but fails the preregistered baseline comparison. No promotion.

Latest CPU smoke: five 2-second inputs, 1250 hops, no compute deadline misses; worst per-trial p95 .333131 ms; worst observed hop 2.09273 ms against 8 ms budget. Median RTF .0343721 (~29.09x real time), median corpus neural processing 67.58 ms / 2 seconds. These are GitHub CPU timings, not device latency or Skydive comparisons. Logs inspected; no raw artifact replication claimed.

Next one fixed learned speech-onset detector and matched near-only controls distinguish onset-rule limitation from acoustic suppression. No threshold search.
