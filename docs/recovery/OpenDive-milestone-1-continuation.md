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

## Live Notepad and cross-window objectives

Runtime `8a01aec939ac01664827a69391c4852e4b1840df` connects the
existing Windows broker to the role-scoped UIA document value. A real
runtime ID, a verified child HWND, a process epoch and a single eligible
document are required. The ordinary flat control inventory still excludes
document values. Discovery exposed the expected writable ValuePattern on
the installed Notepad provider. Actual document text remains local.

The Workbench can select one additional read-only Windows source. Exact
source and destination identities are pinned independently. Immediately
before mutation, OpenDive reobserves the approved source and compares its
identity and text. No action is sent to the source. The Workbench uses the
same objective entry point for this transfer and for an editor operation.

| Exact-release Workbench objective | Independent result | Wall time | Model calls |
| --- | --- | ---: | ---: |
| Copy an open Notepad document to a new text file | New file matched the editor and original disk contents were unchanged | 2.296 s | 1 |
| Transfer the open Notepad text into a second Windows application | The receiving application's independent witness matched and the source remained unchanged | 2.398 s | 1 |
| Replace an exact phrase in Notepad and export a new workspace copy | The independently read editor and new file both contained the replacement. The original disk file was unchanged | 1.470 s | 0 |
| Close the source while the destination action awaits approval | Both receiving fields remained unchanged | 2.194 s | 1 |
| Replace a phrase appearing twice in the open document | The runtime refused the ambiguous fragment and the document was unchanged | 0.638 s | 0 |

The three positive broker traces record first useful verification at
1.610 s, 2.254 s and 0.756 s respectively. Scripted approval times were
0.135 s, 0.145 s and 0.161 s. The five objectives used three real Gemini
calls and 1,427 reported tokens on the billing-disabled project.
Reused document regression inputs and disjoint new cases are identified in
the archive. The preserved earlier candidate traces include a role
validation failure, a planner abstention and an edit/export contract that
was refused before dispatch. The explicitly specified local replacement
path resolves duplicate matches without inference.

The prior browser and native regressions were exercised separately. The
dynamic festival form completed on the exact release but had an abstention
on an earlier repeat without a G3 change. This is intermittent model
behavior. The existing public browser broker, workflow checkpoint and
learned skill routes remain available through their existing interfaces.

The new output is a workspace copy of the verified live editor buffer.
In-app Save As, overwriting the original, autonomous file opening, general
application launching across multiple stages, Calculator arithmetic,
public search and multi-tab Workbench objectives, live icon-only Sol,
multi-stage learning and durable objective resumption remain open. This
narrow evaluation does not replace a balanced 40-objective campaign or
the original frozen qualification. The original contract and holdouts were
left unchanged.
The exact release completed the selected browser-to-Windows positive and
duplicate-target negative. Both focused browser positives passed, including
the dynamic form that abstained on an earlier run. A separate moved
custom-control regression verified the intended click in 1.765 s. Across
these retests and the five document Workbench cases, the exact runtime
verified seven of seven positives and stopped correctly on all three
negatives. Nine model calls reported 4,081 tokens. No false completions or
unexpected mutations were observed in these trials.

The local optimized build and hosted Windows package share the committed
source revision. The artifact manifest distinguishes executables built by
the local and hosted toolchains. The hosted Workbench workflow run is
50742530395. Raw traces preserve the experimental failures and the exact
release outcomes separately.

For reproduction, run `tools/milestone_workbench_document.py` with the
exact executable and a new evidence JSON path. Use a disposable Notepad
session. The edit-and-copy trace used `--edit --save-copy --case-file
research/milestone-1/document-workbench/local-copy.json --case routing-sheet`.
The transfer trace used `--transfer` with the fixture executable compiled
from `research/milestone-1/ObjectiveWindow.cs` and case `handoff` from
`research/milestone-1/document-workbench/fresh.json`. `--stale` closes the
owned source during action review to verify refusal. The test key is read
from the previously authorized Gemini environment and is never persisted.

The exact hosted Windows package passed install, upgrade and uninstall.
The installer signature status is NotSigned. The release manifest and
checksums cover both the local and hosted builds.

## Scoped public research and restart recovery

Runtime `f8efa2b5c33603616780eb5067144f46ce4be3eb` extends the Workbench
objective loop through the existing isolated G3 browser and G2 native
brokers. Open **Task scope → Public research pages** and review up to three
exact HTTPS addresses. The broker retains a separate tab per approved page.
The planner selects by passage position. The runtime rechecks the exact
passages and their source URLs before displaying them, creating a new named
workspace text file, or filling one approved native field. Destination
actions require separate review. Browser pages have read-only grants.

| Requirement | Evidence and status |
| --- | --- |
| Public tab navigation and verified export | Live RFC and Python.org pages opened in separate tabs. The runtime checked the source documents and the written file. Open-ended search, navigation to newly discovered links, and substantive synthesis remain open. |
| Multi-application objective and learning | Live RFC excerpts reached the owned Windows field and a separate fixture witness confirmed the exact value. A second window used a fresh native identity and reduced planner calls from two to one. General app discovery and arbitrary cross-app effects remain open. |
| Parameterized output | A verified learned research recipe reused the selection for a different explicitly named output file. The first successful export took 6.253 s and one call. The reused export took 3.703 s with zero calls. The stored recipe contains source fingerprints. Equivalent-instruction matching across paraphrases remains open. |
| Restart recovery | Workbench was recreated after a pause before output. A fresh broker session reverified the excerpts and wrote the output in 2.312 s with zero calls. A second resume failed before dispatch. Resuming after an uncertain mutation remains unsupported. |
| Unfamiliar visual-only controls | The existing G4 route is retained. This pass had no verified, authorized live Sol endpoint and gathered no new unfamiliar icon-only execution evidence. |
| Balanced application-independence evaluation | Still open. These are focused development checks. The 40-objective cohort and 90% requirement are unverified. Original frozen requirements and holdouts were unchanged. |

The native transfer took 9.316 s with two calls. Replay took 7.765 s with
one call. An RFC documentation-range task failed its first live evaluation
when the model omitted a source and passed a development retest in 6.700 s.
An absent-target task correctly abstained after two calls and created no
file. The Python.org task finished in 7.513 s, but independent review
failed it because one alleged supporting passage was only a heading.
The runtime verified traceability and output fidelity, while the study
still recorded a semantic failure. One exact-revision training attempt also
stopped on HTTP 503. The raw traces preserve both failures and the earlier
IANA header refusal. Across the exact-revision runs, there were 11 model
attempts and 10,816 reported tokens on the billing-disabled project.

The exact hosted x64 Windows package passed install, upgrade and uninstall
on its disposable Actions runner. The installer is unsigned. The
[release manifest](../../evidence/milestone1-f8efa2b/build-manifest.json)
records separate local and hosted executable hashes, since the toolchains
differ. Three focused tests passed for read-only grant enforcement and
validated citations and output names.
The hosted development checks also passed all five authenticated graph
cases and all eight checkpoint cases, with zero outside requests.

Run `tools/milestone_workbench_public.py` with the exact executable and a
new evidence JSON path. `--learn` exercises a renamed output.
`--transfer` takes the owned Windows fixture compiled from
`research/milestone-1/ObjectiveWindow.cs`. `--checkpoint` checks restart
and single-use consent. `--case` takes one of the case files in the
[evidence bundle](../../evidence/milestone1-f8efa2b/OpenDive-Public-Research-Evidence.zip).
The test uses its authorized Gemini key from the existing environment and
does not persist it.

## Source discovery and semantic support

Runtime `7dc68cbe9949e576f81a6201e1543448ab9cc0f2` adds two Workbench
scope choices. **Discover public sources** proposes up to three encyclopedia
search terms. The Workbench requests approval for the exact terms and
separately for the returned article URLs. It reads public introductions
through Wikimedia's API using the broker's pinned HTTPS transport and
rechecks the returned article identity before use. This route supports
answers, comparisons, and a workspace export. The named-page route retains
isolated tabs and exact native-field transfer. [MediaWiki OpenSearch documentation](https://www.mediawiki.org/wiki/API%3AOpensearch)

**Discover installed application** proposes one display name from the
instruction. The existing native broker requires a unique packaged identity
from the Windows catalogue, exact activation approval, and fresh HWND and
process-epoch binding. The exact release opened Calculator from a task
with no preselected window and independently confirmed the unchanged
display in 10.406 s with two model calls. An earlier attempt activated the
application but stopped on HTTP 503 before reading it.

| Requirement | Evidence and remaining limitation |
| --- | --- |
| Research without preselected URLs | The exact release discovered, compared and exported two cave formations in 15.770 s with three calls. The earlier eclipse comparison succeeded in 11.223 s. The current index is English Wikipedia, and discovery reads introductions. General-web search, traversal of newly found external links, and discovery-to-native handoff remain open. |
| Semantic outcome verification | Selection and support are separate requests. The support request receives only the chosen excerpts, candidate answer and intent. The broker rechecks source text and output separately. The previous Python.org heading case stopped before writing. The Fresnel case still produced a false completion by omitting the requested optical purpose. |
| Fresh practical evidence | One of three final-build discovery probes passed independent review. The Fresnel case was a false completion and the orbital case stopped without usable evidence. The formation case had an earlier development attempt before the citation fix, so this group cannot be counted as an unseen qualification cohort. |
| Native and cross-application orchestration | The runtime can discover one packaged app and perform its supported native objective. The named-page route can hand off verified data to one approved editable field. General application discovery across multiple stages and arbitrary document opening or in-app saving remain open. |
| Learning and resumption | Recipes and prewrite checkpoints require semantic support and bind fingerprints to source URLs. Pre-verifier recipes and checkpoints cannot bypass the new check. Generated prose is excluded from stored recipes and checkpoints. General equivalent-intent reuse and recovery after an uncertain mutation remain open. |
| Unfamiliar visual-only controls | The existing configurable visual provider and G4 verifier are retained. No authorized live Sol endpoint or fresh icon-only execution was verified in this pass. |
| Milestone 1 | Open. The balanced 40-objective campaign, 90% completion threshold, and zero-false-completion requirement are unverified. The frozen contract and holdouts were preserved. |

Raw traces include model refusals, the provider failure, the malformed
citation response, and the gap between broker verification and independent
review. A result marked verified by the Workbench still counts as a failure
when it does not satisfy the full instruction.

The exact-release native handoff took 6.354 s with three calls. Learned
replay into a fresh window took 3.612 s with one call. A single-source
checkpoint resumed in 1.844 s without inference and refused a second
resume before dispatch. Two multi-source checkpoint attempts failed
before saving a receipt. The contradictory routing claim correctly
abstained without creating a file. The exact-release traces record 20
model attempts and 10,921 reported tokens on the billing-disabled
project. [Raw traces](../../evidence/milestone1-7dc68cb/OpenDive-Discovery-Evidence.zip)

The exact hosted Windows package passed install, upgrade and uninstall.
The installer is unsigned. The [build manifest](../../evidence/milestone1-7dc68cb/build-manifest.json)
records the local and hosted toolchains and checksums.

## Complete-outcome checks and 40-case evaluation

Runtime `2aacd864c6d4353e3d81a4cc288b056ffcf69e4d` passes the full research
instruction and its numbered clauses to the selector and independent
reviewer. The broker requires one coverage entry per clause, rejects
missing or repeated entries, and validates cited positions and exact
answer excerpts before any delivery. Independent review checks meaning.
The broker then reobserves sources and separately verifies the effect.
Previous research receipts cannot stand in for the new coverage review.

The Workbench can use a user-configured HTTPS SearXNG JSON endpoint.
Search terms and resulting URLs require approval. OpenDive retains
its pinned transport and isolated read-only tabs. Wikipedia remains the
available default. Its lookup now resolves article aliases as metadata
and requests approval for canonical article URLs before reading them.
No authorized SearXNG instance was available for live verification in
this pass. [SearXNG Search API](https://docs.searxng.org/dev/search_api.html)

Web discovery can feed one approved Windows field named literally in
the instruction. With destination discovery enabled, the existing
Windows catalogue can activate one explicitly named packaged app
after verifying research support. The destination still needs fresh
window identity, a unique editable control, exact action consent, and
independent verification. This route does not implement arbitrary
multi-application scheduling or unbounded link traversal.

The [declared practical cohort](../../research/milestone-1/objective-coverage-cohort.json)
was frozen before evaluation. The separate Fresnel regression stopped
before export when coverage was incomplete. The orbital regression
reached planning after canonical article resolution, then stopped on
HTTP 503. The known deterministic document edit-and-copy still passed
in 1.471 s with zero model calls. These regressions are separate from
the cohort results.

| Practical capability | Declared | Attempted | Verified |
| --- | ---: | ---: | ---: |
| Public discovery | 6 | 6 | 0 |
| Document editing and export | 6 | 6 | 0 |
| Browser-to-Windows handoff | 6 | 6 | 0 |
| Learned handoff replay | 6 | 3 | 0 |
| Restart recovery | 6 | 0 | 0 |
| Unfamiliar installed apps | 5 | 0 | 0 |
| Opaque controls | 5 | 0 | 0 |

The billing-disabled provider returned HTTP 429 during the third
learning case. The runner stopped model use after 44 attempts and
23,134 reported tokens. Of 40 declared cases, 21 were attempted and
none reached independently verified completion. There were no observed
false completions or unauthorized mutations among those attempts.
Document paraphrases fell through the local parser to invalid or
declined native contracts. Research failures included insufficient
support, malformed reviewer responses, abstention, HTTP 503 and HTTP
429. The stricter review currently fails closed too often to deliver
reliable handoff, learning or recovery on fresh inputs. The missing
19 cases remain in the denominator. [Evaluation results](../../evidence/milestone1-2aacd86/evaluation-summary.json)

Eight local objective tests passed. The hosted x64 package passed
install, upgrade and uninstall. The test package and its unsigned
installer are recorded for reproducibility. Milestone 1 remains open,
and this build should be treated as a failed functional evaluation.
The original frozen contract, holdouts and historical evidence were
preserved. [Build manifest](../../evidence/milestone1-2aacd86/build-manifest.json)

### Local document follow-up

Runtime `917fb58219d061651e89183db622eb870f5ad91f` composes a quoted
replacement with a separately scoped new workspace copy. The parser
requires the full instruction to match and checks whether the workspace
scope appears before or after the filename. Unconsumed requests still
fall through to the normal approval-bound planner. The broker observes
exactly one old fragment, rechecks the edited buffer and independently
reads back the new copy.

All six [separately declared document cases](../../research/milestone-1/document-workbench/composition-validation.json)
passed in the actual Workbench, with unchanged originals and no model
calls. They took 1.343 to 1.582 s each. This follow-up used no inference
credentials. The duplicate-fragment probe stopped in 0.554 s without
editing or writing a copy. Five focused native objective tests passed.
The original 40-case results remain attached to their
original revision and were not rescored. General orchestration still
requires fresh cross-application, browser, visual, reuse and restart
evidence.

The follow-up Windows package also passed install, upgrade and
uninstall on its disposable CI runner. The unsigned installer,
portable package and exact executable are covered by the
[follow-up checksums](../../evidence/milestone1-917fb58/SHA256SUMS).
The [document traces](../../evidence/milestone1-917fb58/OpenDive-Local-Document-Evidence.zip)
include the independently observed buffers, workspace copies and
ambiguous-fragment refusal.

The [objective recovery report](OpenDive-objective-recovery.md) follows
this release. It traces the 21 failed objectives, records the controlled
model comparisons and two recovery pilots, and links the tested recovery
runtime. Neither pilot cleared the threshold for another balanced run.
