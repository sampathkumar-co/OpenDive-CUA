# OpenSky with local Whisper tiny.en

Development replay only, using the retired audit A manifest. The pinned OpenSky module and 20 ms PCM boundaries remain identical. Separate the cost of endpoint splitting from recognition using the entire two-second input as an offline diagnostic. Test both isolated voice plus noise and WebRTC desktop cancellation. No model calls to remote services, command execution, desktop or live microphone.

The two streaming arms share the 13-block endpoint. One waits until submission to transcribe. The other invokes OpenSky's original six-block prefetch and cancellation logic. The worker serializes recognition. An aborted request still costs compute, but the response is discarded. No approval or input may follow from a partial transcript. Log only output text, metadata and hashes.

Score exact single-word matches after lowercasing and removing punctuation, counting extra submissions and missing results as failures. Also count cases with any standalone stop result on other words or playback alone. Full clips include silence through two seconds. No end padding or forced flush in streaming arms. Verify each event timeline against the archived replay. Test all 120 triplets. The first 12 stop cases with WebRTC also run at wall-clock speed in alternating arm order. Report timing only on paced runs. Include all 12 in the within-250-ms denominator and report actual submission counts separately. A transcript is not a worker cancellation.

Keep early recognition experimental unless there is a latency improvement without fewer correct responses or increased false stop cases in either route. Check individual changes and compute costs. This engineering comparison does not qualify G5 or establish generalization. The remaining speakers stay reserved.
