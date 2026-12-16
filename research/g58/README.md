# G5.8 frozen diagnostic

Reuse DTLN 128 and the existing Silero 6.0.0 detector (same 0.5, two 32-ms frames as G5.1). No new weights, tuning, or utterance-specific heuristics. Single new candidate DTLN/Silero; compare 360 retired cases to frozen sparse 86/89/29 using the existing Pareto criterion. Reproduce DTLN/RMS 59/89/9 and DTLN/sparse 65/93/1 before interpreting. Near-only controls are diagnostics, not candidates: raw RMS/Silero and DTLN RMS/Silero with zero playback, same near signal and background noise as in G5.1. Report all strata and failures, retain emission clock. The paired near-only construction inherits the original diagnostic's simulated subtraction/clipping assumptions; no physical device generalization claim.

Local environment still cannot resolve github.com and lacks LiteRT/ONNX Runtime. Require real CPU preflight with both models before full replay. No held-out speakers or changes to production contract. Preserve results on failure.
