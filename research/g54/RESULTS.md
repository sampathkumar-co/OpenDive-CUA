# G5.4 decision — retain baseline

[Replay run](https://github.com/sampathkumar-co/Opendive/actions/runs/49710028029) on eb40fe264cd098cec47d4ff3c6273ee383f81e5e. No production change. Neither endpoint policy is suitable for enabling cancellation. The revised development targets also failed.

| Audio | Policy | Pause ≤250 ms | Exact stop confirmed ≤1200 ms with valid pause | Both deadlines | No final |
|---|---|---:|---:|---:|---:|
| Near (120) | Native |105|0|0|104|
| Near (120) | Bounded |105|48|47|0|
| Playback (120) | Native |53|0|0|111|
| Playback (120) | Bounded |53|1|1|91|
| Paced playback repeats (12) | Native |6|0|0|12|
| Paced playback repeats (12) | Bounded |6|0|0|10|

Zero exact confirmations by 250 ms. Only the paced repeats use wall time. Results are shadow decisions on retired data. There were 45 premature pauses on playback stops and 120/120 false pauses on playback without user speech, versus 0/120 false pauses near. Ordinary speech triggered pauses on both routes. Neither policy falsely confirmed the human noncommands. Bounded decoding gave exact text for 70/120 other near words and 16/120 with playback. No claim of general intent accuracy.

Both policies confirmed 8/15 synthetic commands. Native falsely confirmed 1/3 truncated commands and bounded confirmed 3/3. No other synthetic negatives were confirmed. Recognition can produce a complete word from incomplete input. A final transcript alone is insufficient.

Run `python3 research/g54/verify.py` from repository root. All 732 recorded inputs including repeats match G5.3. Of 60 regenerated synthetic probes, 40 matched and all 20 en-us+f3 waveforms differed in hash. Cause unknown. Use synthetic counts only within this run. Model archive checksum is recorded for reproduction. No new holdout used.

## Separate pause experiment

Run `python3 research/g54/agreement.py` on the compact events here or pass the paired.jsonl from g5_opensky.py. This exploratory rule latches a pause at the later of two detections within the existing 250 ms budget. It consumes sparse and WebRTC-filtered OpenSky timestamps only. It never confirms a command.

| Detector | Timely stops /120 | False pauses /120 |
|---|---:|---:|
| Existing sparse |86|29|
| OpenSky with WebRTC |65|14|
| Require agreement |55|0|

Agreement missed 40 stops and paused late for 25. It caught 73 other words on time. Reject as a replacement. Zero observed false pauses on reused negatives gives no guarantee on unseen inputs.

The next experiment should isolate residual playback from actual speech using the render reference before endpointing. Measure missed stops and false pauses together. Require independent data before promotion. Keep the frozen G5 contract and avoid tuning thresholds per clip.
