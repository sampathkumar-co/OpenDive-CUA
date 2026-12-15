# G5.1 development replay

Use retired audit A only, 360 matched two-second inputs. Rebuild exactly and verify hashes and onset labels. No tuning against reserved speakers. No live helper, device, command interpretation or worker changes. The WebRTC desktop canceller replaces the sparse fit, retaining the same three consecutive 20 ms blocks at RMS 0.018. Feed 10 ms render then capture packets at zero reported device buffering, cold state per input. Never provide simulated path delay or onset to the filter. No noise suppression or automatic gain. Compare raw input, archived sparse, archived sensitive and WebRTC. Record every failure. The negative reduction metric measures total background power reduction, including noise.

Before viewing results, require fewer playback false pauses, no decrease in timely stops or ordinary speech pauses versus sparse overall and no regression in either room type before considering independent evaluation. Do not claim qualification. Never modify G5 metrics. Use the workflow in .github/workflows/g51.yml to reproduce. Green CI indicates completion of measurement only.

## Speech detector comparison

[First replay](https://github.com/sampathkumar-co/Opendive/actions/runs/49619553359) showed 13/120 false pauses with WebRTC echo cancellation versus 29 with the original sparse fit. Timely stop pauses dropped from 86 to 63, ordinary from 89 to 86. Reject direct substitution.

Second experiment uses an unchanged audio path and adds WebRTC VAD mode 2 for three 20 ms frames and Silero VAD 6.0.0 CPU ONNX at probability 0.5 for two complete 32 ms frames. No endpoint padding, no lookahead, no delay compensation. Silero ignores the last incomplete 16 ms. Each detector runs on raw and cleaned signals, with fresh state. Same criteria as above. No threshold sweep. Do not use reserved speakers until a candidate passes. This compares pauses, never recognized commands or active worker termination.
