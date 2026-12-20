# Gemini 4 Live observation binding and visual grounding

## Verdict

Keep Gemini 4 Live for voice, conversational screen understanding and review-only proposals. On the billing-disabled project, host-bound Live correctly selected two detected custom controls and correctly rejected a duplicate and an absent target. The tested candidate inventory failed to cover several visible controls. The trial does not support using Live as the sole visual grounding provider or giving it action authority. The existing native, browser, visual and specialist routes remain available.

## What the original experiment shows

The original files from revision 170567b are unchanged. The diagnostics in this report disregard the model frame string only for retrospective scoring. They never rebind a historical answer or change the original score.

| Factor | Finding |
| --- | --- |
| Frame identity | All 20 attempts failed the frame requirement and 17 emitted a proposal. Bypassing the frame requirement only for diagnosis leaves one center hit in 12 present-target attempts and one correct abstention in eight absent or ambiguous attempts. No additional box reaches the original IoU threshold. |
| Transport ordering | The runner issued separate realtime video and text messages. Google documents concurrent modality streams with unspecified cross-stream ordering. The manually bracketed cold series used a 250 ms lead yet only returned one structured proposal per attempt with incorrect identifiers and no correct centers or abstentions. The lead did not establish image consumption when the model selected a target. |
| Stale context and synchronization | The persistent PNG series repeated one wrong identifier on three distinct images. In the candidate-box series, the padlock turn discussed the previous Pin channel control. The next three tool latencies were 0.068, 0.065 and 0.090 ms after the final send, consistent with responses already queued. The log cannot assign each of those calls to its originating turn. |
| Tool call handling | The original runner recorded the first matching function name and returned at the first turnComplete. It did not record per-message terminal status, require a single invocation or reject interruption. A turnComplete can end one spoken segment while the interaction remains in progress. The archived logs cannot establish how many failures that caused. |
| Image availability | Separate audio-with-image controls recognized the application and button label. This establishes that the transport could deliver visible content in those trials. Several archived grounding attempts lack image-usage evidence linked to the selection, and provider token counts cannot show which feature the model used. |
| Coordinates | Five proposals exceeded the supplied pixel bounds. Other wrong proposals already fell inside the pixel bounds. A coordinate convention mismatch explains invalid ranges, but the logs cannot uniquely determine the convention or distinguish a misidentified target from a projected correct target. |
| Perception and candidate discovery | The earlier candidate-box run still requested arbitrary coordinates. The cold failures rule out persistent history as an explanation for every miss. The new controlled selection run shows that detector coverage can fail before a model can return a valid location, and that the model can still emit an invalid status/ID pair or no tool call. |

[Live WebSocket reference and modality ordering](https://aistudio.google.com/api-reference/live) · [Gemini 4 Live interaction status](https://aistudio.google.com/docs/live-api/thinking) · [Model capabilities and Free tier](https://aistudio.google.com/docs/models/gemini-4-live)

## Host binding

The revised development runner uses a fresh, non-resumable socket for one immutable submitted image and one question. The host records the submitted-image digest and snapshots the candidate geometry locally. The function name is unique to that observation. The runner records send and receive milestones, watches for output before submitting the question, requires exactly one expected invocation with a provider response ID, rejects interruption, and waits for terminal completion and reported image or video usage. Unknown candidate IDs and target/abstention contradictions are refused. The provider never supplies the frame identity or executable geometry. The acknowledgement declares that no action was executed.

The 1.25-second image lead is an experimental variable and gives no image-consumption guarantee. The binding isolates the source observation at the host. Image token accounting is corroboration for the one-image session. The runner has no action path and its result carries no broker approval. Audio and ordinary screen conversation retain the existing production path.

## Actual inference

Both development series used the synchronized Windows release at 3cfadb384a17ec204973d05d15167a0bab2b0c6b for candidate discovery. Local discovery received the actual image and no target label or reference box. Only development images reached the confirmed billing-disabled service. No microphone audio, real user screens, credentials, or captured frame files were written to the evidence directory.

| Cohort | Strict grounded results | What failed |
| --- | --- | --- |
| Foreground Nimbus panel via WGC | 4/5. Two of two covered custom targets reached IoU 1.0, the duplicate was correctly marked ambiguous and the absent target was correctly rejected. Five of five responses were bound by the development protocol. | The flat-control detector missed the native button despite exact UIA identity and a local OCR proposal. Live returned not_found for the present button. |
| Original five synthetic layouts with the frame labels removed | 0/5. One of five model responses met the binding and schema checks. | The detector returned zero candidates on every rounded layout. Three tool calls returned one false not_found and two invalid target/none pairs. One request timed out without tool or terminal output. One completed with image usage and no tool call. |

On Nimbus, time from the question send to the tool proposal ranged from 657.964 to 1,129.651 ms. Full wall time including connection, the image lead and completion ranged from 2,746.016 to 3,319.608 ms. These five observations exceed the frozen 250 ms perception requirement. Gemini reported 252 input image tokens per Nimbus observation and 15,826 total tokens across the five observations. Remaining quota was unavailable. No billing change or paid fallback was used. The replay initially hit the local capture decoder's RGB scanline requirement before any model call. The runner now encodes the same synthetic pixels with the capture format's Sub scanlines.

The results favor deterministic routing when UIA or browser semantics can resolve the target, and show a viable review-only Live assist when local discovery provides useful coverage. They establish neither general target coverage nor attended voice/control performance. No frozen qualification verdict changed.

## Reproduction

Run these on Windows with the existing OpenDive executable, Python, Pillow 13.0.0 and websockets 15.0.1. The voice credential is read from the existing environment variable, and the inference flags require the operator to confirm a billing-disabled project. Use fresh output paths.

```powershell
python -B tools/test_bound_live.py
python -B tools/test_voice_live.py
python -B tools/benchmark_bound_grounding.py .\opendive.exe .\nimbus.json --confirmed-free-project --live-only --native-control
python -B tools/benchmark_live_candidate_replay.py .\opendive.exe .\archive-replay.jsonl --confirmed-free-project
```

Raw proposals, geometry, local observations, timing, provider usage and the unchanged-score diagnostics are in evidence/g45-gemini-unified-dev. The existing archive remains at evidence/g45-live-multimodal-5b2158b.
