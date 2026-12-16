# G5.3 independent keyword pause and transcript confirmation

Development only. No device input, network transcription, desktop execution, live cancellation or automatic resume. The state machine is a shadow decision. Use the retired G5.2 PCM inputs and verify their hashes and the corresponding OpenSky start and submission boundaries.

## Protocol before scoring

- A persistent CPU sherpa-onnx GigaSpeech Zipformer spotter consumes 20 ms frames, one thread, threshold 0.25, score 1, one trailing blank as in the original experiment. Keywords are stop and cancel. First hit latches a protective pause. Do not use an alignment timestamp retroactively.
- Feed the same blocks into the pinned OpenSky local endpoint. A separate CPU process transcribes complete utterances using the pinned local Whisper tiny.en model. No pause requires a transcript. Confirmation requires a keyword in the first open utterance and a matching complete approved phrase. If a new utterance starts before completion, reject pending confirmation. A wrong transcript can still falsely confirm. Never execute based on this research adapter.
- 120 recorded stop words, 120 other words, 120 negatives per route, near and WebRTC. Repeat the first 12 WebRTC stops at real time. Report first keyword arrival from estimated onset, count early triggers as failures, report confirmation separately. No clock correction. Unpaced replay is audio position only, and process scheduling can affect pending decisions.
- 60 additional synthetic probes from three eSpeak NG settings. Include positives, negations, mentions, similar words, truncated stop and controls. No score on synthetic latency. These are diagnostic cases. Final transcript only can reject a negation after an unwanted protective pause.
- Require improved timely pauses versus the original sparse 86/120, fewer false pauses than 29/120 in the playback route, and zero false confirmations before considering independent evaluation. Any observed failure of the 250 ms p95 confirmation objective also blocks promotion. No threshold sweeps or held-out speaker access.

Run the g53 workflow to reproduce. A green workflow denotes complete measurements, never G5 qualification.
