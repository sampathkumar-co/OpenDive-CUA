# OpenDive G2 and G4 compatibility follow-up

The integrated Windows release is based on 2a9f76daa0de95b850010435f88723399480b2d3.
The development branch adds opt-in native selection negotiation, a local visual
shortlist, and corrected OCR geometry. The frozen contract, holdout fixtures,
thresholds and prior results are unchanged. The development results below are
scoped to owned windows and are insufficient for formal qualification.

## Native execution

| Published result | Count | Evidence and disposition |
| --- | ---: | --- |
| Verified | 15 | Internet Options tab selections. An independent oracle confirmed five paired goals on each build in this follow-up. |
| Windows elevation required | 60 | Event Viewer, Services, System Configuration and ODBC Administrator returned Win32 error 740. The runner kept the ordinary Windows token. |
| Application unavailable | 30 | WordPad and 7-Zip were absent in the published environment. Neither was installed or substituted. |
| Discovery failed | 42 | Task Manager and Resource Monitor accounted for 15 each. PowerShell ISE accounted for 12. |
| Independent precondition refused | 3 | The ISE View menu had ExpandCollapse and lacked SelectionItem. The original instruction and score require selection. |

Task Manager and Resource Monitor exposed one same-process UIA pane each.
Owned child HWNDs existed, and the census found no foreign child HWNDs.
Task Manager's standard tab was hidden. The visible Resource Monitor
tab exposed its container without UIA descendants. The existing independent
MSAA probe also failed to obtain a usable child inventory there. The ISE
root exposed 175 UIA elements, with four published selectors absent and the
View menu present. This session had one 1920×1080 monitor. Mixed-DPI and
multi-monitor behavior still needs physical coverage.

An explicit role of zero requests a review-only exact-label selection proposal.
The worker checks visibility, ownership, privacy, the supported selection roles
and uniqueness. It resolves and rechecks the real provider role and process
identity. The existing broker requires separate approval to execute the exact
proposal, and strict UIA continues to reject missing runtime IDs. The owned
WinForms list and tab were selected through their MSAA provider and confirmed
by native selection state. Both absent-label controls refused.

The Internet Options comparison verified 5/5 typed baseline selections and
5/5 role-negotiated selections. Dispatch p95 was 37.671 ms and 38.091 ms,
respectively, using nearest rank for each five-task sample. The negotiated
path measured discovery, provider preparation, revalidation, dispatch and
verification as separate phases. These measurements leave the frozen
10 ms dispatch target unmet. The published 53.981 ms figure stays attached to
the original 15 dispatched actions. The new exact-label route does not supply
a provider for a hidden or inaccessible control.

## Visual grounding and capture

The local review worker recognizes exact label tokens, supports an optional
action verb and a bounded horizontal relation to a unique OCR anchor, preserves
duplicate counts and limits the shortlist to 16. A proposed control surface
must enclose the label geometry and be uniquely plausible. When local evidence
cannot resolve the target, the result marks the review for direct grounding or
reports ambiguity or incomplete OCR. The inventory and shortlist carry the
capture digest and grant no input authority.

The moved fixture initially returned no OCR on all three attempts. Diagnostics
identified the near-horizontal WinRT rotation guard. The updated review path
projects word rectangle corners around the image center before matching a label
to a surface. More strongly rotated inputs still report incomplete OCR.
This path leaves the existing action matcher and independent outcome verifier
in place. [Microsoft WinRT OCR rotation documentation](https://learn.microsoft.com/en-us/uwp/api/windows.media.ocr.ocrresult.textangle)

On the initial physical research build, one contextual query reduced the raw
inventory from 60 candidates in the duplicate query to 24, with a single
shortlisted control surface. The eight individually approved reviews measured
394.111 ms cold and 89.788 ms at p95 over seven warm observations, from
request handling through review. Warm OCR and geometry processing p95 was
10.697 ms. Separate capture, processing and end-to-end fields remain in the
raw evidence. These are small local development measurements. Historical Sol
results of 111/200 strict boxes and 1.851 s p95 remain separate. No inference
was invoked and no API cost was incurred in this follow-up. The four-route
model comparison, unfamiliar icon-only performance and 95% qualification
accuracy have no new result.

A physical WGC run on the integrated executable recorded 1,278 frames,
127.752 FPS and 1.501 ms changed-region p95. One tile had no observed edges and
two had four observed transitions for two producer edges. A research build
recorded 1,379 frames, 137.861 FPS and 1.377 ms changed-region p95. One tile
had no observed edges. Both runs received all 64 producer notifications and
retained zero raw frames. The three incomplete trials on the integrated
build therefore include both a miss and extra transitions. WGC sample
timestamps within a producer interval do not identify the tile's actual pixels.

The archived DXGI diagnostic already used the matching output adapter and
reported HRESULT 2289696772 from both duplication entry points in a console
session. This follow-up used a separate GDI sampler over the approved
foreground fixture's selected test pixels, with a white reference and
foreground and privacy checks. It sampled both colors, including dark on
31 tiles. WGC observed all 32 pulses in that paired run. This supplies a
second source of sampled desktop pixels. Physical panel presentation and
the causes of unsampled pulses remain open. The sampler retains classifications
and timestamps only.

## Integrated workflow and release status

The production broker trained an owned visual skill, replayed it after the
target moved and its label changed, and independently verified the visual
witness. The replay first opened and filled a disposable browser form using an
owned workspace file. The browser fixture observed the expected fill and zero
out-of-scope requests. Training and replay each produced exactly one click
in the intended row. An unscoped duplicate produced no click. Those cases
used zero model calls.

The previously published integrated ZIP and unsigned installer remain the
release artifacts. The existing exact-build soak continued during this work.
The development executable and portable package are separately identified by
their source revision and hashes. Candidate installer dispatch was rejected
by automatic approval review as outside the focused campaign. Release signing,
independent G1 review, the broader G2 and G4 cohorts, attended G5 validation,
full G6/G7 qualification and matched G9 evidence remain outstanding.


## Exact development build and physical results

Source revision **1884585c799a60e4ec53998d02fe49b0828ce2f3** used local MSVC with Rust
1.98.1. Windows all-features verification passed 260 tests, with 11 ignored.
All eight hosted workflows completed successfully on the exact source revision.
The four owned inventory checks passed on physical Windows. The original and
moved layouts had 8/8 and 3/3 correct control rectangles, each checked
against an independent fixture rectangle with at least 0.80 overlap. The
duplicate and unavailable cases withheld a unique proposal. No review
dispatched input or called a model.

| Physical review | Cold end-to-end | Warm end-to-end p95 | Warm inventory p95 |
| --- | ---: | ---: | ---: |
| Original position | 365.152 ms | 89.781 ms | 10.799 ms |
| Moved position | 359.681 ms | 117.142 ms | 16.816 ms |

The times are from eight and three reviews respectively. The final local
workflow measured 815.372 ms to train, 1926.533 ms
for the cross-application replay, and 492.562 ms to refuse
the ambiguous control, from process launch to verified completion or exit.
The evaluation supplied no direct Sol or native-only match for that workflow.
No comparative advantage is inferred.

The final WGC plus GDI run observed all 64 producer edges and left
3 incomplete WGC trials. The GDI observer returned
97 bounded samples with the white reference and
saw dark on 30 tiles, including the tile with four WGC
transitions. Neither sampled dark at the two tiles with zero WGC transitions.
The test cannot decide if those particular short states reached the display.
The exact WGC-only control measured 134.089 FPS with
2 incomplete trials and 64
state hints. All failures remain recorded.

[Hosted Windows G2/G4 compatibility results](https://github.com/sampathkumar-co/OpenDive-CUA/actions/runs/50635855338).
[Hosted G3 browser and API regression](https://github.com/sampathkumar-co/OpenDive-CUA/actions/runs/50635855468).

The executable, package and exact integrated installer hashes are recorded
in the evidence directory alongside the development matrix and raw results.

## Reproduction

Build with the existing Windows MSVC toolchain. The compatibility workflow
contains the two fixture compilation commands and the unattended CI probes.
The physical probe scripts require normal access to the owned foreground
window. The native paired tab probe also requires a non-elevated token.

~~~powershell
cargo test --release --all-features --locked
cargo build --release --all-features --locked
python -B tools/g2_provider_development.py opendive.exe ProviderProbe.exe --negotiate-role
python -B tools/g4_inventory_fixture.py opendive.exe visual_fixture.exe moved.json --layout moved --query 'Click publish right of North lane' --expect-query-matches 1 --expect-shortlist-status one_label_requires_review --expect-control-row 0 --batch-count 3
python -B tools/g7/hybrid_replay.py opendive.exe visual_fixture.exe hybrid.json --cross-app
$env:OPENDIVE_PHYSICAL_VALIDATION='1'
python -B tools/g2_internet_options_development.py integrated.exe opendive.exe
python -B research/g4-transient-observation/screen_pixel_timing.py opendive.exe desktop-pixels.json
~~~

The prior release's G5 attended checklist remains the procedure for collecting
physical voice evidence. G10 publication, branding and discoverability remain
a future milestone outside the 74 frozen requirements. Preserve the incomplete
native and capture outcomes when reviewing any subsequent release candidate.

