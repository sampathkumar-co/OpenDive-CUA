# OpenDive Milestone 1 integration preview

The active Workbench has one objective entry point for the approved local
browser page and Windows application scopes. It defaults to showing **Plan
objective**. The operator still opts into model access. With both scopes
selected, the supported direction is an approved browser text source into
a Windows destination. Typed tasks and voice transcript drafts use the
same entry point. Native and browser legacy recipes remain available.

The Windows adapter sends semantic control labels and capabilities to the
configured model. It keeps native field values, runtime IDs, window
handles and local source contents on the host. The model returns a bounded
typed outcome proposal. OpenDive obtains approval of the proposed outcomes
and each exact mutation, refreshes the approved target, checks that the
source and preconditions still hold, dispatches through the existing broker,
and checks final state. Replacements, ambiguous controls and uncertain
effects stop the task. A later effect that changes an earlier outcome fails
the final objective check.

An approved browser source remains in the same isolated context for
observation, reading and revalidation. The planner sees source labels. The
host carries the exact text locally from the browser to the native broker.
Workspace file transfers use the existing guarded read operation and check
the approved file value immediately before dispatch.

The installed-application scope uses the Windows catalogue and exact
packaged application identity. The activation requires separate consent
and reports readiness independently. The post-activation task is bound
to that window and process epoch. The only launch scope currently offered
by this entry point is an explicitly named eligible packaged application.
App absence or ambiguous matches are refusals.

For a single visual effect with an explicit independent outcome witness,
the native adapter can request the existing G4 acceptance path. It binds
fallback to the previously observed Windows root and process epoch.
Local spatial OCR and the configured remote provider remain available
through that broker. Remote image sharing, the fresh proposal and the
exact input each retain their existing approvals. A native mutation may
never be retried through the visual route. Protected-content and
foreground rules apply even during development tests.

This preview supports bounded Windows field edits, checkbox changes,
eligible tab selections, specified local reads and the demonstrated source
transfers. It leaves arbitrary application launch and control, persistent
document saves, public web research, general multi-application routing,
new objective skill induction and durable objective resumption open.
Prior typed G6/G7 skills, checkpoint behavior, and model and voice settings
remain available through their existing pathways. The original frozen
qualification contract and historical failures remain separate.

## Release evidence

The deliverable is the Windows product preview built from
`2c598103a008fd0dcef21733dd26f12c13c1d492`. Its Workbench, browser and
native objectives share the live approval protocol. The checks below use
local Windows or browser evidence as their oracle. A model success claim
alone never contributes to the score.

| Cohort | Verified positives | Expected stops | Model calls | Reported tokens |
| --- | ---: | ---: | ---: | ---: |
| Owned development forms and transfers | 9/9 | 3/3 | 12 | 5,698 |
| Frozen fresh Windows forms and transfers | 4/4 | 1/1 | 5 | 2,448 |
| Installed Windows Internet Options tasks | 5/5 | — | 8 | 4,089 |
| Browser objective overlap | 1/1 | — | 2 | 967 |

The first-pass release results cover 23 scored cases, including 19 positive
tasks. The owned forms had zero false completion claims and matched the
independent expected state in all 17 cases. The base preview at `a65b1e6`
verified 0/3 of the three matched positive Windows or transfer cases and
reported three false completions across the four matched cases. The
unified preview verified 3/3 positives and correctly stopped the case in
which a later effect invalidated an earlier requirement. The baseline
`unexpected_state` column measures an oracle mismatch, which includes
unchanged fields after failed completion. It does not count unauthorized
dispatches.

Owned development positives took 2.894 s median and 3.676 s p95. Fresh
positives took 1.584 s median and 2.291 s p95. These are small-sample
nearest-rank p95 figures. Time to first verified action was 2.724 s median
in development and 1.460 s in fresh validation. Installed settings tasks
took 3.466 s median, and the browser overlap completed in 4.736 s.
The raw traces distinguish approvals, model requests and verified steps.
The measured approval responses were scripted for the owned tasks and
cannot estimate a human's review time. The billing-disabled Gemini project
handled the 27 calls and returned 13,202 total reported tokens across
these four first-pass cohorts. Provider responses supplied no cost value.

The exact Windows release passed all eight hosted workflows. The
installer lifecycle verified a per-user install, upgrade and uninstall
with the unsigned package. The local Workbench passed 12/12 checks,
including a synthetic voice draft routed into the live broker,
consent rejection and emergency cancellation. Physical speech remains
outside this milestone. Existing learned browser and workspace transfer
replay passed after an initial focus-related trial failed. Its moved-target
replay took 1.978 s, used zero model calls and produced one independently
observed intended click. The ambiguous case produced no click.

## Requirements matrix

| Capability | Status | Evidence or remaining limitation |
| --- | --- | --- |
| Single Workbench objective entry point | Verified | Native, browser and browser-to-Windows dispatch use the packaged runtime and shared approvals. |
| Native control discovery, edit and verification | Verified on measured scope | Owned forms and real Internet Options tabs. The tested routes include field updates, tab activation, newly observed controls, missing and duplicate targets. |
| Installed application activation | Partially verified | Owned Calculator activation verified exact application readiness in 676.454 ms. Reading the display did not complete. General app opening, calculation and document saves remain open. |
| Browser objectives and verified transfer | Verified on measured scope | Isolated loopback browser, changing form and fresh exact text transfer. General public search, navigation across tabs and authenticated new objective routes are open. |
| Local visual and remote specialist handoff | Implemented with failed live end-to-end checks | Existing G4 broker remains the execution boundary. The painted-control trial failed first on foreground and then on grounding. No icon-only success or authorized live Sol result was collected. |
| Replanning and scope safety | Verified on measured scope | Newly revealed fields, absent or duplicate targets, changed earlier outcomes and emergency stop. Arbitrary multi-stage recovery and safe durable objective resumption remain open. |
| Learning and reuse | Existing route independently verified | Zero-model cross-app replay remains available. New model-led objectives do not induce and resume new learned skills automatically. |
| Voice-to-objective input | Software verified | The existing Gemini Live transcript draft enters the same objective broker. No attended microphone or speaker evidence. |
| Original qualification | Pending | The 74 frozen requirements, holdout and thresholds were preserved. The older release's soak completed 52 cycles with zero failed cycles, but its longest sampling gap was 2,411.912 s and the result did not qualify. |

The practical 90% target is not established for the broader heterogeneous
milestone. The scored cases disproportionately cover native and transfer
paths, and the independent visual probe did not complete. Keep the original
qualification and this scoped release verdict separate.

## Reproduction

Build the source revision with the locked dependencies using
`cargo build --release --locked --all-features`. The local build used
the existing x64 MSVC toolchain, Windows SDK 10.0.22621.0 and cached
dependencies. The hosted Windows workbench workflow built, packaged and
verified its separate binaries. See the workflow run identified in
`ci-milestone.json` and the hosted package manifest for exact revisions
and dependencies. `SHA256SUMS` records each delivered file.

The owned Windows form source and the development and fresh inputs are
under `research/milestone-1`. Compile `ObjectiveWindow.cs` with the
installed .NET Framework C# compiler, referencing `System.Windows.Forms`
and `System.Drawing`. Run `tools/milestone_native_cohort.py` with that
fixture, the exact release executable, the desired cohort JSON and a new
output path. Give `--python` the isolated interpreter containing
Playwright and its installed Chromium. The standalone harness requires
Windows pywin32 and a separately authorized billing-disabled Gemini
project. Keep credentials in the environment or secure product settings.
No real application data is needed for these evaluations.

## Follow-up candidate and release selection

Development candidate `5c6bdec08ec8adf00623c32ae8731624886cad4b` added
hosted-window observation and sent a task with no eligible semantic
controls to local visual grounding. On the independently moved painted
fixture, the model proposed a visual operation with the intended outcome
witness. Grounding found no eligible candidate and the window reported zero
clicks. This proves the approval and proposal route reaches G4. It leaves
the actual visual target unresolved. The new hosted-window handling has no independent Calculator display
read evidence.

The first repeat accidentally selected a system Python without Playwright.
That caused a browser-worker startup failure on both revisions. The raw
attempts are retained. The harness now preflights the selected interpreter,
and the same browser-to-native task passed on both builds with the existing
Playwright interpreter. With the corrected setup, `5c6bdec` verified
2/4 fresh positives and stopped the ambiguous case. It abstained on two
typed objectives, including the dynamic hangar form on both repeat runs.
The `2c59810` release passed all four corresponding fresh positives
across the original run and the repeat with the corrected browser leg.
The candidate is kept in branch history with the live traces. The product
source retains the earlier runtime and packages. The workbench packaging
and checksums in this report use only `2c59810`.
