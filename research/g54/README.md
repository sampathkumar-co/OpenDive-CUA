# G5.4 streaming experiment

Keep the frozen G5 gate unchanged. Compare native Vosk endpointing against an early final after 320 ms of quiet following a protective pause. Use a fresh recognizer per trial. Ignore partial text and never force a result just because the test file ended. All decisions are shadow events with no actuator.

Engineering targets are a protective pause within 250 ms and correct final confirmation within 1,200 ms from estimated onset, with at least 95% intent accuracy. Report the joint rate, misses and false confirmations. Also score the original 250 ms window. An audible response within 1,500 ms is a separate development goal alongside the original 800 ms requirement. Neither response deadline is measurable here.

Reuse all retired G5.2 audio with sample hashes checked, 12 paced playback repeats and synthetic phrase probes. Offline timestamps are audio positions. Paced repeats include recognition work after stream start. This is development data only. Do not promote on replay alone. G1, live microphone, end-to-end response, consent, action suppression and independent validation remain separate.
