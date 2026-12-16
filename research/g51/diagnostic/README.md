# Matched speech preservation and startup diagnostics

Use the retired audit A only. No live change or independent holdout. Reproduce cold WebRTC pause timestamps and the 360 archived input hashes before accepting a result. Compare WebRTC to SpeexDSP with a 250 ms filter, synchronous 10 ms packets and the same unmodified 3 x 20 ms RMS pause rule. No parameter sweep.

- Near uses the isolated speech plus matched noise without render. Raw near is the unfiltered control. It tests the pause rule itself.
- Cold begins from a fresh state. Only this condition is eligible for the existing G5.1 comparison against sparse. Require fewer false pauses with no loss of timely speech in either room type.
- Warm uses two seconds of different playback through the same simulated room before the identical test segment. The last 200 ms of reference is silent to clear the echo tail. Reset pause scoring at the boundary, report preamble false pauses separately, and never promote on warm scores. The test estimates adaptation effects in an idealized stable room.
- Difference between speech-present and speech-absent outputs estimates incremental speech response. Report peak absolute cross-correlation lag over 0–200 ms for pairs with normalized similarity at least 0.5 and projected gain over all pairs. Nonlinear filters can change background processing when speech arrives. These estimates are proxies, never timing compensation or proof of intelligibility.

Keep early, late and missed pauses. The timestamps are audio positions, excluding CPU, devices, recognition and worker delays.
