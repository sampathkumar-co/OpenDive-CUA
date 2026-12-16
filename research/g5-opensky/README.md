# OpenSky component replay

[Run 49705378605](https://github.com/sampathkumar-co/Opendive/actions/runs/49705378605) used the [pinned implementation](../../tools/windows-g5/opensky/README.md) on retired audit A. Each route saw 120 stop recordings, 120 ordinary recordings and 120 negative controls. All 360 archived microphone hashes and labels matched. The near-only control removes playback, so the negative is noise alone.

| Speech-start rule and input | Stop within 250 ms | Other speech within 250 ms | False pauses |
|---|---:|---:|---:|
| OpenDive sparse reference | 86 | 89 | 29 |
| OpenSky with playback removed | 95 | 113 | 0 |
| OpenSky with raw mixed audio | 22 | 18 | 120 |
| OpenSky with WebRTC desktop cancellation | 65 | 88 | 14 |

Keep OpenDive's current baseline. The WebRTC combination reduces false triggers but loses 21 timely stop events. On raw audio the first callback was early on 95 stop cases. OpenSky normally requests browser audio processing. This standalone replay does not measure Electron, live devices or whole-product performance. Transcription callbacks were instrumented stubs. No claims of recognized stops, model accuracy or worker latency.

The local speech module can start speculative recognition after six silent blocks and submit after thirteen. This exposes 140 ms of potential overlap at 20 ms per block. The automated test verifies cancellation of the early attempt when speech resumes. The real latency saving requires an actual recognizer. Keep speculative work local and never allow it to approve or execute actions.
