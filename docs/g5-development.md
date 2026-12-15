# G5: offline voice development baseline (2026-12-15)

Status: **development evidence only, NOT qualified**. Base: a3df55f. Frozen gates/contract-v1.json unchanged. G1 remains a qualification dependency.

## Design
A separately built local Windows System.Speech helper runs asynchronous recognition and synthesis concurrently. It accepts a bounded English-US grammar of 12 phrases mapped to three read-only workspace intents or terminal STOP. The helper opens the default microphone only on an explicit live invocation; its stdout carries bounded intent/stop events, never audio. No cloud, cache, desktop or speech approval is permitted by the experimental Rust CLI. Existing policy, exact console approval, worker cancellation and verification remain intact. EOF, timeout, invalid UTF-8, oversized lines, unknown messages and duplicate intents terminate the session. The parent terminates/reaps the helper on exit. This is not an installer, signed helper, or sandboxed speech process. Only run an explicitly trusted helper you built from the source. The user must explicitly opt in to live capture.

## Reproduce
From Windows PowerShell in the repository root:

    .\tools\windows-g5\build.ps1
    .\target\g5\voice.exe --synthetic-bench
    cargo test --locked --offline --no-default-features --lib voice::tests -- --nocapture

For a manual, consented live dry run (do not use a sensitive workspace):

    .\target\debug\opendive.exe C:\path\to\disposable-workspace --voice-helper "$PWD\target\g5\voice.exe"

Add --execute --isolated only where the existing isolation policy is supported; console approval is still necessary. Press Ctrl+C for a non-speech stop. The microphone is not used for the synthetic benchmark.

## Evidence and limitations
- Actual installed Windows speech synthesis and recognition: 119/120 generated utterances mapped correctly (99.17%), with one low-confidence rejection. All 30 synthetic stop utterances recognized. 12 grammar phrases, two installed US-English voices, five rate settings. Audio generated and decoded in memory, not real-time microphone capture.
- Offline waveform decoding p95 7.143 ms, maximum 50.386 ms, includes recognizer call on complete prerecorded in-memory waveform. NOT voice response latency.
- Three Rust voice tests pass; 100/100 pending approval cancellation trials, p95 46.208 ms in the targeted run. This measures protocol injection plus cancellation-aware approval, NOT speech-to-stop latency or active dispatch. Test faults include malformed/unknown/duplicate events and stale queued intent after stop.
- Locked offline no-default-features all-targets suite: 66 passed, 0 failed, 10 intentionally ignored. Explicit G1/G2 interactive probes were not rerun. Native helper built with installed .NET Framework compiler.
- Source has no audio-upload path and uses local Windows speech APIs. Independent network/OS audit of the live speech process is still needed; no privacy qualification claimed.
- Existing G1 worker cancellation may leave an uncertain outcome for an already dispatched operation; there is no claim of rollback or zero side effects after spoken stop.

## Remaining qualification work
Measure all six frozen G5 metrics using independently labeled human utterances, actual microphone and speaker endpoint timing, varied accents/noise, speech overlap during real output, active supervised tasks and an independent action/network oracle. Count rejected intents and failed trials; no exclusion or replacement. Confirm zero actions after confirmed stop and zero unconsented audio transmissions. Measure response start from end-of-utterance to audible output and interruption from spoken stop to supervised quiescence, not from parsed protocol events. Qualify G1 first; do not write a passing gate record on the basis of the generated-audio or protocol fixture alone.
