# G5.1 diagnostic decision

Keep both replacement filters experimental. Neither met the cold-start comparison. [Run 49704385929](https://github.com/sampathkumar-co/Opendive/actions/runs/49704385929) replayed the retired audit A at cb424d4. Each column uses 120 cases. Timely means a pause within 250 ms of estimated onset. No semantic stop was tested.

| Condition | Timely stop | Timely other speech | False pauses without speech |
|---|---:|---:|---:|
| Archived sparse with playback | 86 | 89 | 29 |
| No playback, raw | 94 | 108 | 0 |
| No playback, WebRTC | 84 | 105 | 0 |
| No playback, SpeexDSP | 90 | 106 | 0 |
| Cold WebRTC | 63 | 86 | 13 |
| Warm WebRTC, scored segment only | 77 | 95 | 5 |
| Cold SpeexDSP | 21 | 16 | 118 |
| Warm SpeexDSP, scored segment only | 27 | 20 | 111 |

The unfiltered near-only condition missed the deadline on 26 stop recordings, including 21 of the 60 quiet recordings. Echo cancellation alone cannot address the fixed volume rule's limitations. WebRTC had a median estimated lag of 8 ms in each condition among correlated stop pairs. Only two of 41 late cold detections fell within 8 ms of the deadline. No offset was applied. Median projected gain for stop recordings was -0.462 dB without playback, -2.642 dB cold and -1.430 dB warm. These are response proxies and cannot identify distortion or suppression as the sole cause.

Warming WebRTC recovered 15 stop recordings while losing one. It also triggered during the preamble in 15 playback-only cases. Across both windows, 17 cases had at least one false pause. The warm run provides a longer exposure and is not directly comparable as a whole-session rate. SpeexDSP produced early pauses on 96 cold stop cases. A zero-lag filter can still perform poorly.

No tuning, new holdout use, production change or G5 qualification. Next isolate speech detection on matched near-only controls before combining it with any new filter. Treat all findings as development data.

Recheck from the repository root with:

    python research/g51/diagnostic/verify_diagnostic.py research/g51/diagnostic research/g51/second51/paired.jsonl
