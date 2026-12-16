# G5.6 predeclared diagnostic — linear AEC tap

The G5.5 cascade removed residual false pauses but did not recover timely speech already lost in WebRTC. Test the native intermediate linear echo-cancelled signal before final suppression. Reuse the existing AEC3 implementation and frozen RMS and sparse detectors. No threshold changes, onset oracle, new holdout, or production promotion.

Use Debian WebRTC 1.3 GetLinearAecOutput (160 samples at 16 kHz), convert internal FloatS16 to normalized PCM. Require a device-free scale sanity check, causal prefix test, and equality of final AEC output with original processing on every replay. The baseline and G5.5 counts must reproduce before comparison. Inspect all 360 retired cases and all room/gain strata; report failures and no finite p95 where applicable. Compare both linear/RMS and linear/sparse against sparse baseline 86/89/29 with the same Pareto criterion. A better result warrants separately frozen unseen tests, not deployment.

Source API: https://sources.debian.org/src/webrtc-audio-processing/1.3-3/webrtc/modules/audio_processing/audio_processing_impl.cc/ (GetLinearAecOutput). No new recognition model or added latency budget. No real device timestamps or streaming runtime integration; this is a component diagnosis.
