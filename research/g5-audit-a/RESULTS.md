# Audit A decision — do not promote the sensitive detector

[Original run](https://github.com/sampathkumar-co/Opendive/actions/runs/49614136458) at 10322bd58a2e7d756e098c9b40b76e4fc5c68a62. This recording set is retired. Future changes may use it for regression checks only. Reserve all unused speaker buckets 6–9 for separately preregistered work. Run python research/g5-audit-a/verify.py to recompute results and check the archived file hashes without downloading any audio.

| Offline outcome | Sparse | Sensitive |
|---|---:|---:|
| Timely stop pause | 86/120 | 83/120 |
| Early stop pause | 16 | 25 |
| Late stop pause | 17 | 12 |
| Missed stop pause | 1 | 0 |
| Timely ordinary speech pause | 89/120 | 83/120 |
| Playback false pause, simple | 0/60 | 0/60 |
| Playback false pause, dense | 29/60 | 37/60 |

Neither variant has a finite overall stop p95 under the preregistered handling of early and missing results. Both paused in time on 77 identical stop recordings. Nine benefited only from sparse and six only from sensitive. This small difference does not establish superiority. In playback alone, sensitive added eight false pauses and corrected none. Quiet stops improved from 36 to 39 of 60 but normal-level stops fell from 50 to 44 of 60.

The run tests transfer from synthetic development audio to recorded single words and different simulated playback. It cannot isolate the effect of speaker, phrase, noise, onset scoring or echo changes. Automatic reference times can be wrong. Dense playback alone is sufficient to cause false pauses without a person speaking. Investigate echo suppression on development audio before considering a different speech threshold. Keep live settings unchanged.

The detector has no semantic decision here. These are audio-position measurements. No G5 pass, microphone test, production latency estimate, independent security review or human task success is implied. A green audit indicates the measurements completed.
