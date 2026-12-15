# G5 paced audio test â€” 2026-12-15

Base commit: 2bccb68. Windows laptop LAPTOP-MRNU23B2. No physical microphone or speaker used. No gate qualification.

## Method

The same asynchronous recognition, intent and stop callbacks used by the live helper are exercised with local synthesized PCM delivered at 16 kHz, signed 16-bit mono, in real time. Four command/stop combinations, three voice/rate settings, 600 ms inter-utterance gap. The output goes to a paced in-memory sink, not a speaker. End-of-utterance is estimated from the last sample above amplitude 240 plus 10 ms. Response latency is first output write minus command end; stop latency is confirmed speech event minus stop end; output quiet is SpeakCompleted minus stop end. These are software-stream timings, not physical acoustic timings. The sink blocks until the time corresponding to the submitted PCM bytes; it can overestimate hardware cancellation delay. No audio is retained. The probe observes speech detection and hypotheses without changing stop policy.

## Evidence

- Initial adapter setup threw NotSupportedException at SpStreamWrapper.Length.
- Adapter V1: 0/12 trials, no intent recognized; short reads were not accepted. See paced-v1-failed.log.
- Adapter V2: first valid trial, command/stop correct, response 520.505 ms, stop event 468.724 ms, output quiet 1033.029 ms. Process crashed on a late RecognizeCompleted callback setting an already disposed event (ObjectDisposedException, exit -532462766). See paced-v2.log and this record.
- Fixed shutdown race by guarding the completion callback under the same terminal-state lock. V3: completed all 12 trials without that crash, correct command and stop in 12/12, overlapping output in 12/12, output canceled in 12/12, no post-stop INTENT events. All 12 failed the interruption criterion. Nearest-rank p95 with n=12 equals max: response 531.099 ms; stop event 513.372 ms; output completion 1178.576 ms. See paced-v3.log.
- Four additional diagnostic trials: exact stop hypotheses at 301.891â€“425.699 ms after stop end, also beyond 250 ms. Second speech detection occurred before or shortly after the end of the stop phrase, but it is not an intent classifier and cannot establish safe stopping with background speech/echo. See paced-probe.log.

The first three logs retain earlier development outcomes, not interchangeable evidence on the final revision. Benchmark exit status is now nonzero if any trial fails; earlier logs had exit zero for completed campaigns even when criteria failed.

## Reproduce

    .\tools\windows-g5\build.ps1
    .\target\g5\voice.exe --paced-bench
    .\target\g5\voice.exe --paced-probe

## Conclusion

Do not claim G5 complete or compare these timings directly to Skydive. The local recognition backend fails the 250 ms interruption requirement under this software-stream fixture. A faster independently validated interruption path is needed (streaming keyword detection or conservative barge-in, with echo rejection and measured supervisor quiescence). Human microphone trials, physical speaker timing, active desktop/browser task cancellation, and independent audio/network audit remain open. No post-stop protocol intent events is not the same as zero post-stop computer actions. Frozen contract unchanged.
