# OpenDive Milestone 1 continuation

The preview adds verified reads from hosted Windows apps, transfer from an
approved native or browser observation to a new workspace text file, local
visual clicks on text-bearing custom controls, and training of reusable
native edits from Workbench objectives. The Milestone 1 completion decision
remains open.

## Runtime

- Packaged activation carries the exact approved HWND and process epoch
  forward. The engine can use the verified hosted child for UI Automation
  without confusing another same-title host window with the approved one.
  The planner worker receives the fact that launch already succeeded.
- Read-only display metadata uses a stable accessibility identifier where
  available. The live value stays on the host. The broker reobserves the
  value as an independent final condition.
- The local visual route requests exact control text and a separate row
  anchor. It binds both to the same frame and uses the existing G4 review,
  foreground, fresh input and independent outcome checks. Ambiguous
  duplicate controls stop before input.
- A read goal can export to one explicitly named new workspace-root .txt
  file. The operator approves the exact local output. The source, target
  identity and text are rechecked after approval. The workspace broker
  creates the file exclusively and a separate read verifies its contents.
- Explicit Workbench learning admits only complete verified native edit
  recipes with reusable selectors. G6 stores operation types and parameter
  slots. The Workbench can reuse the recipe with exact quoted field names,
  fresh controls and new values while model access is off.

## Direct evidence

| Capability | Verified result |
| --- | --- |
| Calculator activation and display read | Actual Windows Calculator recorded readiness in 645.250 ms. The model requested the read-only result control. The runtime returned 'Display is 0', independently confirmed through Windows accessibility, with zero native mutations. Harness wall time 4.313 s. |
| Calculator to workspace file | Actual Calculator display read and new file contents agreed with the independent accessibility oracle. No Calculator mutation. |
| Custom-rendered visual control | On the moved painted interface, Flash-Lite selected Publish in the South lane. Local G4 dispatched one click and verified 'Transfer recorded'. The independent fixture observed exactly the intended row. Wall time 3.487 s. |
| Custom-rendered duplicate negative | Without the lane, the runtime stopped, with zero clicks. The foreground refusal from an earlier concurrent trial is retained separately. |
| Browser to document from Workbench | The owned browser page's text was independently read back from the actual workspace output. The same route refused an existing destination after exact-file approval and left the original text intact. |
| Learned native replay from Workbench | A real model-assisted objective taught one verified edit. A fresh window accepted a different value through G6 in 0.388 s with zero model calls. Training took 2.100 s and one call. |

The browser-to-file and native-to-file operations create verified plain text
files. Editing and overwriting existing files through a native editor or
file picker remain open. The Calculator test reads the live display and
does not yet calculate a requested expression. The visual tests exercised
custom-rendered controls with text, including duplicate labels. Opaque
icon-only controls and live Sol remain open. No explicitly authorized free
live Sol endpoint was configured for these tests.

General multi-application planning, public search, multi-tab research and
authenticated natural-language objective sessions remain open. The older
typed workflows and checkpoints are preserved. Durable resumption of
new model-directed objectives has not been demonstrated. Recipe training
and replay are verified for bounded native edits. Natural-language
recognition of arbitrary paraphrases of learned workflows remains open.

The original 74 qualification requirements, thresholds and holdouts were
left unchanged. The follow-up reuses the previous fresh development
cohorts for regression. It does not establish a new 40-objective balanced
holdout or the 90% Milestone 1 target. Raw traces distinguish provider
failures, unsupported cases, model abstentions and exact verified effects.
Scripted approval timings are reported separately. Billing stayed disabled
and no paid model inference was requested.

## Reproduction

Use the exact runtime revision and provided Windows artifacts. The hosted
package uses the pinned Workbench Windows workflow. Source for the owned
form is in `research/milestone-1/ObjectiveWindow.cs`. The painted fixture
is `tools/g7/visual_fixture.cpp`. The raw archive contains each launched
case, runtime metrics and independent oracle result. The Workbench probes
are `tools/milestone_workbench_export.py` and
`tools/milestone_workbench_skill.py`. The Calculator probe requires either
a fresh disposable Calculator session or explicitly identified previously
verified disposable instances. Test credentials stay in process memory.

## Exact-release regression and delivery

Release source is `2abb41cd819fb9a04faf41b6946e1cfbe87c98be`.
The hosted Workbench package used this exact source in run 50736936682.
Installation, upgrade and uninstall passed. The installer is unsigned.
The executable, portable ZIP, installer and local comparison package
are listed by SHA-256 in the manifest and checksum file.

| Evaluation | Verified positives | Correct stops | Model calls | Reported tokens |
| --- | ---: | ---: | ---: | ---: |
| Prior fresh native and transfer cases rerun | 4/4 | 1/1 | 5 | 2,536 |
| Prior fresh browser cases rerun | 5/6 | 2/2 | 8 | 3,513 |
| Installed Internet Options tabs rerun | 5/5 | — | 8 | 4,173 |
| New development scenarios | 6/7 | 2/2 | 8 | 3,307 |

The 27 counted trials completed 20 of 22 positives and stopped correctly
on all five negatives. The browser's dynamic festival form stopped after
Flash-Lite abstained, with no field changes. The Notepad trial opened a
disposable source document, then stopped without changes or an output.
Its live inventory exposed repeated text-block identifiers and tab
controls, but offered no usable document-text control. A separate
diagnostic repeats and records that limitation. These are scoped
development and regression results.

Median verified wall time was 3.769 s for the native and transfer rerun,
2.092 s for the browser rerun and 3.425 s for installed settings. The
Calculator-to-file probe took 7.479 s including its independent
accessibility oracle. The browser-to-file operation through the
Workbench took 3.616 s. The native replay took 0.388 s. In the Workbench
skill training trace, the broker records first useful verification and
scripted approval time separately from dispatch. The warm reuse trace
records dispatch and provider verification separately.

The 29 actual calls used 13,529 reported tokens on the billing-disabled
project. Hourly inference charges are zero at the measured free-tier
configuration while that allowance is available. Paid rates and a
sustained tasks-per-hour estimate were not measured. The archive keeps
earlier provider 503 responses, focus refusals and unsuccessful launch
read attempts alongside the final results.
