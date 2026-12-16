# G5.3 decision — reject keyword-first interruption

[Replay 49708766582](https://github.com/sampathkumar-co/Opendive/actions/runs/49708766582) at 09b52e8. No live desktop or worker was connected. The state machine recorded hypothetical pauses and confirmations. The comparison protocol in README.md was committed before scoring. No threshold or gate was relaxed.

| Retired recorded stops | Detected | Within 250 ms | Confirmed | Median lag among hits |
|---|---:|---:|---:|---:|
| No playback, matched noise | 75/120 | 0/120 | 2/120 | 927.3 ms |
| WebRTC during playback | 40/120 | 0/120 | 0/120 | 969.1 ms |
| First 12 playback cases, paced repeat | 4/12 | 0/12 | 0/12 | 942.9 ms |

Only the paced row uses elapsed wall time. The other rows measure audio position and exclude computation. The two main rows reuse the same speakers. All 732 recorded transcript sequences and endpoint boundaries matched the final-only G5.2 baseline.

71 of 75 near-only and 39 of 40 playback hits arrived after the first utterance was submitted and therefore could not be associated under the strict confirmation rule. The four paced detections arrived 6.8–7.3 ms after their final audio block was due. Most delay already existed in audio position. Hits occupied only 1120, 1440 and 1760 ms from clip start. This is consistent with [sherpa-onnx chunked decoding](https://github.com/k2-fsa/sherpa-onnx/blob/v2.0.4/sherpa-onnx/csrc/keyword-spotter-transducer-impl.h). No attempt was made to backdate detection to an acoustic timestamp.

No pause occurred on the 120 other single words or 120 negative controls in either route. In the synthetic challenge, 23/45 negatives caused protective pauses, including 7/9 negated commands, 6/9 quoted phrases, 8/15 similar phrases and 2/3 truncated stops. None confirmed. The positive synthetic set yielded 13/15 correct hits and three confirmations. Rejecting false confirmations at such low recall does not establish safety.

The dedicated spotter preserved the ordinary transcript path but is unsuitable as the first pause trigger. Keep low-latency speech onset and explicit cancellation separate. A follow-up should evaluate an earlier, reversible pause with an independent command decision, retaining the original spoken-stop deadline. No reserved speakers used.

Verify from the repository root:

    python research/g53/verify_g53.py research/g53 research/g52
