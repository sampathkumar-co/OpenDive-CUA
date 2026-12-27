# Gemini Live screen review and G4/G5 evidence

## Workbench integration

Choose a single Windows window in **Task**. In **Models & privacy**, allow screenshot transmission. In **Voice**, select a conversational Live model, enable **Screen review**, and connect. The existing credential can be selected explicitly or supplied through Windows Credential Manager. Screen sharing is an independent opt-in, and each image requires an exact-frame approval. Gemini Transcribe Live and its optional reasoning and Windows speech chain remain available with screen review disabled.

**Share window** captures once. **Share on change** runs a bounded local WGC watch first. The Rust broker verifies the exact window and its process lifetime, checks the observed crop, discards repeat digests, and asks for permission against the captured digest and destination model. WGC pixels stay in memory. A WinEvent can request a refresh and does not establish compositor presentation. The outgoing queue checks approval expiry, socket generation, mute and emergency stop before transfer. The Workbench queues at most one approved frame and limits transmission to one image per second. It gives an image a short lead over the next audio turn because the provider processes modalities independently.

The voice session stays available while a task runs. Window capture approvals use the same Workbench broker controls as task approvals. Task drafts offered by the model have no execution authority. The user promotes a draft into the existing Task UI, where semantic routing, target freshness, exact action approval and independent verification still apply. Prior Live image context may be stale and has no role in action acceptance. Native UIA, browser semantics, the local OCR/tracking pipeline and configured standalone vision providers retain their existing routes. The Live screen path does not merge DOM/UIA/OCR data or accept model coordinates as actions.

The Workbench supports optional thinking levels for Gemini 4 Live and Gemini Live 1, session resumption and sliding-window compression. It does not enable continuous cloud video. Google also documents a WebRTC-oriented Gemini Live Duplex 1 endpoint on Live Interactions. It is a distinct transport whose availability for this account and performance were not tested. [Live model and transport comparison](https://aistudio.google.com/docs/live-api) · [Thinking and turn boundaries](https://aistudio.google.com/docs/live-api/thinking) · [Live wire API](https://aistudio.google.com/api-reference/live)

## Physical window capture and actual cloud inference

An owned 827 × 490 foreground Windows fixture exercised real WGC. The broker released zero images when sharing was disabled, when the exact upload was denied, when the image digest was unchanged, and after a three-second idle watch. One approved changed frame was released after a real fixture update. A later fresh capture took 336.415 ms through the development broker and approvals. The fixture and approvals were automated, so this is foreground WGC evidence without a human response-time measurement.

The fresh WGC PNG stayed in memory. Gemini 4 Live heard a synthetic question asking for the phrase in the center of the window and correctly spoke “Spectrum verified.” There was one image transmission. First provider audio arrived 375.237 ms after the end of input, and the whole synthetic turn took 9,821.391 ms including the image lead, paced input and response. The provider reported 3,327 total tokens, with modality breakdowns of 92 text, 85 audio and 252 image input tokens and 108 audio output tokens. At published paid rates that is a $0.001872 subtotal for the disclosed modalities. Aggregate and modality counts differ, so this subtotal is incomplete. The confirmed billing-disabled project incurred no paid inference, and remaining account quota was not measured. [Gemini 4 Live pricing](https://aistudio.google.com/docs/pricing#gemini-4-live)

Two separately executed voice-plus-image turns identified both the exact synthetic application and the requested button label. The JPEG variant returned its first audio packet in 300.560 ms after input. PNG returned it in 164.780 ms. Those are transport measurements on individual synthetic trials. Context compression setup was accepted. These short sessions did not measure a compression boundary or long-session memory loss.

## Disjoint development grounding comparison

Five generated interfaces tested three present controls, an absent target and duplicate targets. Each strict result required the current frame ID and either bounding-box IoU of at least 0.5 or the correct abstention. Target-center scores apply only to the three present cases. All transport failures are included in the denominators. The previous 200-screen archive, post-hoc parsing results, and frozen scorer were left intact. These new results do not estimate a gain on those 200 screens.

| Run | Strict result | Target-center hits | Proposal latency, observed maximum | Reported total tokens |
| --- | ---: | ---: | ---: | ---: |
| Gemini 4 Live persistent PNG | 0/5 | 0/3 | 828.657 ms | 18,092 |
| Gemini 4 Live persistent JPEG | 0/5 | 0/3 | 1,234.712 ms | 22,503 |
| Gemini 4 Live cold JPEG | 0/5 | 0/3 | 1,096.159 ms | 12,971 |
| Gemini 4 Live with candidate boxes | 0/5 | 0/3 | 914.283 ms | 34,047 |
| Gemini Live 1 persistent JPEG | 0/5 | 0/3 | 4,849.110 ms | 4,800 |
| Standalone Gemini 3.8 Flash | 2/5 | 0/3 | 11,843.233 ms | 5,237 |
| Standalone Flash with annotated IDs, corrected schema | 2/5 | 2/3 | 15,775.812 ms | 2,493 |

Cold JPEG setup ranged from 897.698 to 1,572.607 ms. Persistent JPEG setup in its separate run was 2,254.186 ms once. Connection reuse saved repeated setup without establishing an accuracy gain. The latency columns include only emitted proposals, and the accuracy denominator includes all attempts. In several persistent tests the provider emitted a stale or mismatched response close to the next send. The sub-millisecond observations belong to unmatched responses. They are preserved in raw output and cannot represent fresh perception. Examples include continuing to discuss an earlier screen after a move. Image-ready metadata and the task broker do not use those responses as action evidence.

Standalone Flash abstained correctly for two cases in the unannotated run. Its present-target responses missed the strict coordinate contract, and one request returned HTTP 503. In the corrected candidate-ID alternative, the successful detections used pre-existing candidate geometry, not model-generated box precision. Three requests timed out. The original candidate schema produced HTTP 400 for all five requests and is preserved in the raw data. Each listed series attempted one image per case. The report keeps the non-Live grounding route because neither Live endpoint demonstrated usable coordinates or absent-target rejection.

## Requirements matrix

| Requirement | Evidence and status |
| --- | --- |
| G4 1080p local capture at least 60 FPS and changed-region p95 within 16.67 ms | Previous physical WGC probe measured 138.888 FPS and 1.412 ms. This pass verified the foreground window export and change gate on a smaller fixture. It did not rerun the 1080p workload. |
| G4 perception p95 within 250 ms | Strict development grounding failed. Observed proposal latency exceeded 250 ms on both Live and standalone runs. |
| G4 accuracy at least 95% over 200 holdout screens | Unqualified. Five-case development diagnostics only. Previous strict 0/200 remains on record. |
| G4 zero missed critical changes | Unverified. WGC watch signals and WinEvents trigger observation. They do not guarantee presentation or sampling. |
| G4 zero raw frame files | No captured WGC frame files were retained by the new sharing path or fixture. The archive includes explicitly generated synthetic assets. |
| G5 100 trials and 95% intent accuracy | Unqualified. These tests used synthetic requests and did not run an attended cohort. |
| G5 p95 response start at most 800 ms and interruption at most 250 ms | Unqualified. The new latency figures are first provider audio packets. They neither measure acoustic onset nor establish physical interruption p95. |
| G5 zero actions after confirmed stop and zero unconsented audio | Existing broker-stop and voice-consent regression coverage retained. Physical trials and formal audit remain outstanding. |
| Echo cancellation, noisy rooms, accents, multilingual physical speech | Speaker-mode capture suppression and headset barge-in remain available. Acoustic echo cancellation for this native path and real-speaker validation remain outstanding. |
| Concurrent real-world native, browser and cross-app workflows with live speech | Production paths are retained and exercised by existing regressions. This pass established WGC plus spoken synthetic input and output. A simultaneous attended cross-application demonstration remains outstanding. |

## Reproduction and attended follow-up

Run development benchmarks with a pinned Pillow 13.0.0 Python environment and the existing WebSocket dependency. Use **only** a confirmed billing-disabled project. The benchmark scripts generate their own views or use the explicitly owned disposable window. They do not handle real user screens. The release package has no Pillow requirement.

```powershell
python -B tools/benchmark_live_vision.py --confirmed-free-project --variant persistent --output ./live-png
python -B tools/benchmark_live_vision.py --confirmed-free-project --variant cold --manual --jpeg --output ./live-cold
python -B tools/benchmark_live_vision.py --confirmed-free-project --variant flash --output ./flash
python -B tools/benchmark_live_vision.py --confirmed-free-project --variant flash-candidates --output ./flash-candidates
python -B tools/benchmark_live_window.py ./target/release/opendive.exe ./wgc-development.json
python -B tools/test_voice_live.py
```

The attended user was unavailable. For a later session, the Windows Workbench **Voice** tab supports explicit microphone consent, push-to-talk or VAD, headset mode and Escape stop. The required physical run needs a consented speaker and hardware audio onset measurements, plus the broker stop and verified outcome logs. A driver queue timestamp or remote packet timestamp is insufficient for the acoustic gates. No unattended sample was substituted for that evidence.
