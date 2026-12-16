# G5.5 frozen development ablation

Hypothesis: residual playback that survives the existing native desktop WebRTC filter may still correlate with the known render reference. Apply the existing, frozen sparse residual fit to the native filter output. Do not adjust either detector's thresholds. The previous WebRTC/RMS baseline must reproduce for every case before scoring.

Use all 360 existing audit A cases (120 each stop, ordinary speech, playback-only). Check exact input hashes, compare the same audio, record early/late/missed/false results and keep missing outcomes in p95. Audio frame positions are not end-to-end wall latency; processing durations are diagnostic only. No new holdout is consumed.

Predeclared decision: candidate must match or exceed sparse baseline timely stops (86/120), timely ordinary speech (89/120), and not exceed 29/120 false pauses, with strict improvement in at least one metric. A failed comparison rejects promotion. An improved comparison only justifies an independently preregistered unseen evaluation; it does not pass G5. Report the full room/gain strata, not merely the aggregate.

This ablation uses an existing library and detector; it does not change production audio or cancellation. Render/capture timestamp synchronization on real devices, actual audible response, semantic recognition, and full G1/G5 qualification remain untested.

Reproduce using .github/workflows/g55.yml. No microphone or physical laptop access.
