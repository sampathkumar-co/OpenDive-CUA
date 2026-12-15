# Recorded speech audit A

**Retired after first scoring.** See [results](RESULTS.md). The current workflow checks archived evidence. To reproduce the first run use [the frozen workflow](https://github.com/sampathkumar-co/Opendive/blob/10322bd58a2e7d756e098c9b40b76e4fc5c68a62/.github/workflows/g5-holdout.yml) at its original revision.

Frozen before first evaluation at detector revision 740f0cd871f17994f98b0e2438118e7f0f0616a5. This measures offline pause timing only. No changes to G1 or G5, no microphone, no intent inference, no worker. A successful CI job means a complete evaluation, regardless of detector performance.

Use the [TensorFlow Mini Speech Commands subset](https://www.tensorflow.org/tutorials/audio/simple_audio) of Pete Warden's Speech Commands. Download as in the workflow, install NumPy 2.3.5 and run python tools/windows-g5/g5_holdout.py mini.zip audit-a. Only metadata, measurements and hashes are saved. Archive checksum recorded at execution. Repeat runs are replications. Once inspected, retire these examples from future blind claims.

## Fixed design

- Deterministic speaker-hash partition and ranking, selected before decoding. Each of 120 stop and 120 other recordings has a different speaker ID. Eight additional IDs supply playback. Reserve buckets 6-9. Speaker IDs are corpus labels, not verified identities.
- Each triplet shares playback, room, noise and onset placement. One stop, one ordinary utterance, one playback-only negative. Compare sparse and sensitive on identical PCM. Balance two gains and two room models. Dense rooms add 1,050 decaying reflections. No replacements.
- Reference onset is the first of two 10 ms bins at or above 10% of peak RMS in the isolated recording before gain. Automatic labels may include breaths or noise. Both types of speech should request a pause. No speech should cause no pause. A pause cannot establish semantic stop recognition.
- Primary outcomes are timely stop count within 0–250 ms, nearest-rank p95 audio-position lag and false pauses per 120 negatives. Early, unscorable or missing detections count as failures and rank after finite lags. Null p95 means insufficient finite observations or a negative control. Show all strata, ordinary responses and failures. No pass record or model selection based on this run.
- Use results as evidence of transfer only for this dataset and playback simulation. Real endpoint, action, privacy and review evidence is still required. New changes need separate, unexamined data.
