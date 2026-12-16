# G5.2 early transcription decision

Keep the prefetch adapter offline. [Replay 49707164876](https://github.com/sampathkumar-co/Opendive/actions/runs/49707164876) used 120 stop words, 120 other words and 120 negative controls per route on retired development data. All 732 records include both streaming modes. No microphone or desktop actions. Only the first 12 WebRTC stop pairs were paced. Unpaced wall times cannot be interpreted as real-time response.

| Exact transcripts per 120 | Full clip | Final only | Prefetch |
|---|---:|---:|---:|
| Voice plus noise, stop | 87 | 76 | 72 |
| Voice plus noise, other | 72 | 78 | 70 |
| WebRTC playback, stop | 45 | 33 | 37 |
| WebRTC playback, other | 53 | 51 | 45 |

Early transcription lost 25 exact matches and recovered 11 over 480 speech inputs. This includes two acoustic renderings of the same recordings. It required 509 decoder calls versus 456 across 720 unpaced inputs, including discarded work. No standalone stop transcript occurred on other words or negative controls. Exact matches require one submission. A stop among multiple outputs is counted separately in summary.json. WebRTC had no submission on 18 stop clips in both streaming arms.

The median wait after submission fell from 70.022 ms to 0.065 ms in 12 paced pairs. Exact matches fell from five to four. Neither mode returned a correct stop within 250 ms of estimated speech onset. The local endpoint waits 13 quiet 20 ms blocks, while prefetch starts after six. The final submission boundary prevents early results from becoming actions. The delay reduction therefore cannot serve as proof of timely interruption.

Keep stop detection and cancellation independent of ordinary command submission. Do not dispatch a partial transcript. No threshold tuning or new speakers were used.

Recheck the archived records from the repository root:

    python research/g52/verify_g52.py research/g52 research/g5-opensky/paired.jsonl research/g5-audit-a/manifest.json
