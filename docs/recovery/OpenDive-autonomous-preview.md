# OpenDive autonomous browser objective preview

The Workbench's **Plan browser objective** mode uses the same production
broker for typed instructions and Gemini Live transcript drafts. This mode
requires the existing model opt-in, an approved loopback browser page and a
configured planning provider. The packaged runtime retains the previous
native, browser, visual, workflow and installer paths.

The agent sends the instruction and the first consented browser control
inventory to the configured planner. Its response is a typed, reviewable
outcome contract for up to four fills, selections, checkbox states, reads
or workspace-file fills. It identifies controls by human-readable labels.
Selecting a concrete automation target stays in the local runtime.

The broker obtains approval of the outcome contract and approval of each exact
mutation. It observes the live document again for each goal and revalidates the
target after approval. It probes for already-satisfied values before dispatch and
rechecks every approved outcome against a final observation. Actions with
uncertain outcomes terminate the session. Values read from approved local
files stay out of inference requests. The broker re-reads the exact source
before dispatch and checks that its contents still match the approved value.

The current scope is one isolated local browser document. Outcome checks
verify the approved form state or returned visible text. The disposable
context does not provide site persistence, submissions, arbitrary desktop
launches, public browser accounts or grounded clicks in opaque native apps.
The earlier G2 and G4 execution paths remain available separately. New
goal planning does not supply a universal multi-application planner,
durable follow-up conversation state or fresh physical voice qualification.

The planner can continue after a verified action reveals an unplanned
control, or when an approved contract explicitly requires follow-up. The
configurable call budget bounds further planning. Local label resolution
naturally accepts a new selector for a unique stable label before a new
approval. Conflicts or missing capabilities fail closed. A 150-second
task deadline, per-operation limits and the existing emergency stop bound
the loop. No source code was copied from UFO, Agent S or UI-TARS. This
implementation builds on the previous source comparison rather than
requiring a reference installation.

## Provider setup

The provider remains user-configurable through the Workbench planning
endpoint, model and Planning gateway credential. The evaluation used the
Gemini 3.5 Flash-Lite model through the Google OpenAI-compatible gateway
using the previously confirmed billing-disabled project. A real availability
request succeeded before the cohort. Model settings for Gemini 4 Live voice
and GPT-6.2 Sol visual grounding were preserved. No remote image was sent
in the objective cohort. [Google's compatibility endpoint](https://aistudio.google.com/docs/openai) · [Google model pricing](https://aistudio.google.com/docs/pricing#gemini-3.5-flash-lite)

The fixture driver permits up to two model calls per task and uses a
disposable, synthetic form. It answers explicit approval prompts automatically. Provider,
approval, tool and end-to-end timings represent that unattended development
driver. Human approval time on a real operator session can differ.


## Attended voice session

Use a disposable browser form, a connected Gemini Live profile and the
objective planning option. Speak an ordinary request, review the resulting
draft and submit it. Confirm the proposed outcome and actions on screen.
Record the independent browser effect and audible completion. Ask for a
second task and interrupt it before approving the next action. Check that
the broker stops and collects no further input effects. Record device,
speech-to-draft time, verification time and stop latency separately.
The automated Workbench test covers a synthetic transcript, the actual
objective entry point and denial of navigation. Physical audio and
multi-turn context remain separate validation requirements.


## Verified development and fresh results

| Outcome cohort | Verified positive requests | Correctly stopped | Model calls | Reported tokens | Verified task p50 / p95 |
| --- | ---: | ---: | ---: | ---: | ---: |
| Development | 15/16 | 4/4 | 22 | 10,130 | 4.106 / 7.920 s |
| Fresh validation | 6/6 | 2/2 | 9 | 4,151 | 2.863 / 10.027 s |
| All 28 cases | 21/22 | 6/6 | 31 | 14,281 | 3.430 / 7.920 s |

These scopes were committed before fresh evaluation. Independent browser
fixture logs provided mutation evidence. The final state checks returned no
false completion or unexpected mutation in either cohort. One otherwise
supported specimen-code request ended safely after the planner abstained.
The measured development success rate was 93.75% and fresh success was
100% within the declared browser scope. No provider charges were incurred
through the confirmed billing-disabled project.

A hidden-field delivery required an initial approved manifest update and
a second real inference after the browser revealed Dock instructions.
The final application snapshot verified both values. Three tasks needed
that extra planning call. In the first repaired smoke run the gateway
returned HTTP 503 at the follow-up. The isolated task stopped with one
verified effect and preserved the raw failure. The full evaluation used
new owned form sessions and finished without provider errors.

The same-provider matched comparison used the previous product preview
on six of the development tasks. The previous runtime verified 3/5
positive requests and falsely reported completion on two cases. One had
a hidden field that never received its intended value. On the other, a
later form update cleared an earlier value. The new path verified 5/5
positive requests and correctly stopped on the changed-state case. The
new path used seven calls and 3,399 tokens over these six cases. The
old path used six calls and 1,799 tokens. These measurements show a
correctness difference on the matched tasks. They do not establish a
general speed or cost advantage.

Across verified tasks, the median time to the first independently
verified useful effect was 3.268 seconds from objective runtime entry.
The median broker wait for scripted approvals was 1.151 milliseconds.
There was no live human approval latency sample. Per-case evidence
records the original request, model calls, tokens, browser tool calls,
replanning, observed mutations and total process time.

## Production regressions and release

The actual Workbench passed all 12 integration checks on the Windows
laptop, including the objective-mode draft and cancellation boundaries.
The previously supported ordered browser development set still passed.
The moved G4 fixture verified three candidate rectangles. A learned
browser-to-desktop cross-application replay independently verified its
outcome in 1.789 seconds with no model call.

The zero-budget trial stopped before any model or browser call. An
additional live model-assisted file test changed its source while the
exact fill approval was pending. The broker refused the fill and the
fixture observed zero mutations. The first freshness harness run matched
the older diagnostic wording and failed its assertion. The evidence
retains that run, and offline checks of the archived result verify the
correct refusal and zero effects with the new diagnostic.

Runtime source **a65b1e6650b30f686695cb5627e2b2034f14c64c** passed all eight hosted
workflows. The hosted package's manifest and executable digest matched
that source revision. Install, upgrade and uninstall passed on the
isolated hosted Windows runner. The installer is unsigned. The output
includes the exact hosted installer, portable package and executable
with checksums. [Windows packaging and lifecycle run](https://github.com/sampathkumar-co/OpenDive-CUA/actions/runs/50643013005)

The earlier integrated release remained at 2a9f76d and its soak was left
running against the original executable. The preview uses the active
product branch and keeps the original 74 frozen requirements and
historical failures intact. Arbitrary native application objectives,
public web multitab search, visual-only autonomous mutation and
persistent voice context still need independent validation. UFO informed
the design. Its missing local runtime dependencies remain a blocker
for a matched execution run on this laptop. The original competitive
qualification remains separate.
