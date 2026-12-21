# OpenDive Milestone 1 selective reasoning escalation

Runtime `ab94eeb6d32855749881bc86bf5c5fad1fc121d9`, branch `research/product-preview`. The pilot exercised the local Windows release on the Sampath laptop. The hosted Windows Workbench and installer job built the same source separately. Its installer passed install, upgrade and uninstall checks. Both builds are unsigned development artifacts. [Hosted release job](https://github.com/sampathkumar-co/OpenDive-CUA/actions/runs/50782324339)

## Workbench behavior

Reasoning escalation is disabled by default. A configured alternate becomes eligible when pre-dispatch validation rejects or cannot use a primary proposal within the task's repair budget, or when independent research review finds insufficient support. HTTP 429, denied approval, explicitly unsupported effects and uncertain mutations stop through their existing safeguards. The alternate sees the same bounded text and evidence used for the current decision. The host keeps verified task state and gates the resulting proposal through normal observation, approval and independent verification. The alternate path sends no screenshots.

In Models, supply the reasoning escalation profile and save a separate credential for its exact HTTPS endpoint. This example illustrates the profile for an authorized Sol account. Use only an endpoint and account you authorize for this workload.

```json
{
  "endpoint": "https://api.openai.com/v1/chat/completions",
  "model": "gpt-6.2-sol",
  "input_tokens": 8192,
  "output_tokens": 256,
  "input_microusd_per_million": 2000000,
  "output_microusd_per_million": 10000000,
  "budget_microusd": 20000,
  "max_calls": 1,
  "failure_threshold": 1
}
```

Call limits allow one or two alternate requests per task and the trigger accepts one to three observed eligible failures. Before dispatch, the host checks a conservative input byte allowance, requests the output cap, reserves a cost estimate from the configured rates and asks approval for the exact provider data. The example reserves $0.018944 for one request. Reported tokens and estimated cost appear in the timeline when available. Provider accounting, transport overhead and pricing changes can differ from the local estimate.

## Matched objective controls

Eight trials used the production Windows Workbench, real HTTPS source material and controlled loopback model responses. Exported files were read independently.

| Matched objective | Primary only | Alternate enabled |
| --- | --- | --- |
| Ordinary review | Verified in 2,842.692 ms, 2 primary and 0 alternate calls | Verified in 1,810.067 ms, 2 primary and 0 alternate calls |
| Uncertain review | Stopped without export in 1,642.290 ms, 2 primary and 0 alternate calls | Verified in 1,773.665 ms, 2 primary and 1 alternate call |

The uncertain pair had identical review messages. Its alternate request honored the configured output cap. The 131.375 ms difference compares a local controlled failure with a local controlled success, including export. Four more negative trials verified no alternate call and no mutation when the failure threshold was unmet, the budget was insufficient, approval was declined, or the primary returned HTTP 429. All eight trial expectations passed. The deliberately selected pair used an alternate on 1/2 objectives when enabled. Live Sol latency, token cost, reliability gain and escalation frequency remain unknown because this session had no authorized Sol endpoint and credential.

## Frozen fresh 12-objective development pilot

| Case | Independent result |
| --- | --- |
| Native A and B | Two passes. Owned Notepad buffers changed as requested, exported copies matched and original files remained unchanged. Both used zero model calls. |
| Installed app A and B | Blocked. Character Map was registered as a classic Start menu app, without the required broker launch and independent font/clipboard witness. Paint was registered as a packaged app, without a prepared disposable canvas and independent zoom/blank-canvas witness. |
| Web A | Retained as a failure. The Workbench marked the dew-point export verified. The frozen exact-word witness required “saturation” and the answer used “100%” relative humidity. The answer also stated what happens below the dew point, without answering the requested condition at it. Counted conservatively as one unsupported completion claim. |
| Web B | Pass. The independently read export correctly identified wind direction and included a supporting original quotation and source URL. |
| Handoff A and B | Two passes. Independent destination readback contained substantive original RFC passages explaining endpoint responsibilities and the overhead of small TCP packets. The unrelated field stayed untouched. |
| Learn A | Failed after Gemini HTTP 429 at the native handoff. Its fixture also attempted a second phase and received another 429. The destination remained unchanged. |
| Learn B and restart A/B | Blocked by the pilot's provider stop after HTTP 429. |

The frozen score was **5/12**, with one unsupported completion claim and no observed unauthorized mutation. Prior pilots scored 6/12 and 7/12, the latter with two false completions. The new run verified both attempted cross-application handoffs and two local-only edits. A different case set and the rate limit prevent inferring a reliability trend. The 10/12 checkpoint failed and the 40-objective evaluation did not run. The original 74 frozen gate requirements and historical evidence were preserved.

The provider preflight verified Flash-Lite model access and live public sources. Remaining request quota was unavailable from the model metadata endpoint. The subsequent 429 is preserved in the raw traces. A follow-up change to the development runner prevents replay after failed training or resume after a failed checkpoint creation. Controlled Windows retests verified that learning and checkpointing each stop after one phase and one 429, with no output file. A separate successful checkpoint retest verified pause, resume and replay refusal using two primary calls across all three phases. The restart emitted a Tk timer warning during window teardown. This change affects the test driver alone.

## Usage and cost

Seven objectives attempted execution. Median objective-to-outcome time was 9,567.593 ms across those seven and 7,884.386 ms across five verified completions. The five provider-dependent objectives issued 16 model attempts, including two observed 429s, and reported 6,716 input plus 246 output tokens. The live pilot made zero premium calls because Sol was unavailable. Actual charges were $0 on the authorized billing-disabled Gemini project and loopback test endpoints. Live premium cost per success is unmeasured.

For a hypothetical paid workload of 30 attempted objectives per hour with the observed average Flash-Lite token mix across all seven attempted objectives, standard rates of $0.30 per million input and $2.50 per million output yield about **$0.0113/hour** for Flash-Lite. At 25% escalation and one Sol review each, adding the archived representative review usage of 2,480 input and 98 output tokens over six calls at $2 and $10 per million yields about **$0.0187/hour** combined. At an assumed 90% success rate that is approximately $0.00042 and $0.00069 per successful objective respectively. These projections exclude voice, screenshots, retries beyond the measured mix, caching, and gateway costs. [Google API pricing](https://aistudio.google.com/docs/pricing#gemini-3.5-flash-lite) · [OpenAI Sol pricing](https://developers.openai.com/api/docs/models/gpt-6.2-sol)

## Reproduction and remaining evidence

Run the matched controls using `tools/milestone_reasoning_escalation.py` with the release binary and a new output directory. Run the development pilot with `tools/milestone_recovery_pilot.py`, the real x64 Windows broker, the owned ObjectiveWindow test executable built from `research/milestone-1/ObjectiveWindow.cs` using the installed .NET Framework C# compiler and its System.Windows.Forms and System.Drawing references, the frozen manifest `research/milestone-1/recovery-pilot-selective.json`, a new output directory, and the browser-enabled Python interpreter via `--browser-python`. Use the authorized, billing-disabled credential for the pilot only. The associated evidence archive retains the original pilot traces and the controlled negative cases.

The scope of this change verifies selective review escalation. It leaves open live Sol qualification, general semantic completeness, arbitrary multi-stage app discovery and classic launch, disposable Paint validation, unfamiliar visual-only execution and fresh learned and resumed workflow results. Milestone 1 remains open.
