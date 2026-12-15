# G5.1 decision — keep all replacements experimental

The original sparse fit remains the development reference. None of the new routes met the [predeclared comparison criteria](README.md). No live deployment or new holdout evaluation is justified.

| Route | Stop timely / 120 | Ordinary timely / 120 | False pauses / 120 |
|---|---:|---:|---:|
| Sparse reference | 86 | 89 | 29 |
| Sensitive | 83 | 83 | 37 |
| WebRTC desktop AEC plus original RMS rule | 63 | 86 | 13 |
| WebRTC desktop AEC plus WebRTC VAD | 0 | 0 | 120 |
| WebRTC desktop AEC plus Silero | 55 | 78 | 8 |
| Raw plus WebRTC VAD | 0 | 0 | 120 |
| Raw plus Silero | 18 | 15 | 120 |

The [first run](https://github.com/sampathkumar-co/Opendive/actions/runs/49619553359) found that the WebRTC desktop canceller reduced dense playback false pauses from 29 to 1 but created 12 in the simple condition, previously zero. Median overall background power reduction was 15.045 dB. Of 120 stops, 41 were late and 16 missed. Reduction in output power alone is insufficient evidence of useful cancellation.

In the [second run](https://github.com/sampathkumar-co/Opendive/actions/runs/49619978366), WebRTC VAD triggered at 60 ms on every playback-only input with and without cancellation. This is a result for this cold-start configuration, not an assessment of all VAD settings. Cleaned Silero missed 23 stops and was late on 42. Its eight playback false pauses were in the simple condition. No detector had a finite overall stop p95 under audit A scoring. Keep early and missing values in the denominator.

## Verification

Run from the repository root:

    python research/g51/validate51.py research/g5-audit-a/trials.jsonl research/g51/first51/paired.jsonl research/g51/second51/paired.jsonl

The verifier checks archived input hashes and onset times, identical common outcomes across runs, frame boundaries and classification for all eight routes. See second51/summary.json for room and gain strata. No recordings are committed. The corpus was already examined and remains development data. Playback was simulated, onsets estimated automatically, and audio time excludes inference and device delays. These tests do not establish recognition or task interruption.

Next diagnostic: measure the change to an isolated nearby voice with playback disabled versus enabled and the same gain. Examine fixed filter delay and startup transients separately before attempting another pipeline. Avoid a parameter search against these results.
