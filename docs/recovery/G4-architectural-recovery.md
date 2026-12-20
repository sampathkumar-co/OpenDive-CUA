# G4 recovery from 8e5500e

## Disposition

The candidate detector improved at native scale and the live broker executed two supervised model-directed clicks correctly in an owned Win32 fixture. The bounded 128-candidate selection did not improve on the Windows pilot and regressed on the fresh set. The review inventory and new measurements are experimental. G4 qualification stays open and the action-capable paths retain their existing candidate, approval, and freshness rules.

## Root causes and controlled wire comparison

The matched wire experiment chose four icon and four text screens by hashing their public case IDs before evaluating outcomes. Every provider received the same source views, exact JPEG bytes within each arm, and the same half-open normalized point scorer. The native arm preserved screenshot dimensions within the upload budget by selecting JPEG quality. The resized arm used the earlier Live dimensional reduction. Some large native images needed lower JPEG quality, so this experiment varies the practical native delivery path rather than isolating pixel count from JPEG artifacts. The pre-existing privacy, screenshot-byte and worker limits remain untouched.

| Provider and protocol | Native strict | Resized strict | Model wall p95, native / resized |
| --- | ---: | ---: | ---: |
| Gemini 4 Live reporting tool | 1/8 | 0/8 | 4.327 / 3.677 s |
| Gemini 3.8 Live reporting tool | 1/8 | 0/8 | 6.304 / 5.674 s |
| GPT-6.2 Sol hosted explicit schema | **8/8** | **4/8** | 2.202 / 4.693 s |
| Gemini 3.8 Flash hosted explicit schema | 4/8 | 5/8 | 16.379 / 13.010 s |

The native and resized wire hashes matched for all 16 JPEGs. Sol's initial retained strict scores were 0/8 in each arm, with separate geometry-only scores of 8/8 and 6/8. The initial Flash run also retains strict 0/8 in each arm, with geometry-only scores of 4/8 each. Sol's corrected native 8/8 has a Wilson 95% interval of 67.6–100%. Native and resized arms reuse their eight source screens, so pool neither the arms nor the model runs as independent samples.

The initial hosted prompt omitted the literal target status while the Live reporting function supplied an enum. The strict initial hosted results remain zero. A separate geometry-only diagnostic decoded fences and treated found as an alias for target without changing those historical results. The results from the explicit-schema rerun are the fairer comparison. The hosted services use one text-object response and Live uses one reporting tool callback. The measured wire hashes do not establish identical server preprocessing.

Both Live models accepted native frames up to the test suite's byte limit and reported similar image-token counts on the smaller and native variants. Exact codec output and host projection were verified. Frame-dependent strict refusal survived schema errors and missing or mismatched callbacks. The available evidence attributes earlier failures to distinct causes: a historical stale-frame and status-contract problem, losses from image reduction, a limited delivered-image representation, and incorrect target grounding even after frame and response checks. The provider's internal image dimensions and reasoning cannot be directly observed. Similar reported token counts alone do not prove internal downsampling.

| Gemini 4 Live follow-up | Strict result | Observation |
| --- | ---: | --- |
| Medium-size image | 1/8 | Similar reported image tokens to automatic native |
| Native JPEG with explicit high media resolution | 3/8 | 527–532 reported image tokens, one incomplete turn |
| Native, normalized box | 2/8 | All eight callbacks bound |
| Native, pixel point | 0/8 | All eight callbacks bound |
| Native, pixel point with dimensions in prompt | 0/8 | All eight callbacks bound |
| Targeted crop seeded from the preceding model point | 3/8 | Five bound responses, no reference target geometry used for the crop |
| Eight fresh Windows screenshots | 0/8 | Seven sent and one exceeded the native JPEG budget |
| Archived candidate layouts, synthetic SAPI audio trigger | 5/5 | Five review-only calls on seen layouts, with pacing and a different sample from prior text 7/10 |

Fresh Live sessions bound 4/5 turns in a separate ordered five-screen diagnostic. A persistent socket bound the first turn, encountered pre-query traffic on the second, and rejected it and withheld the remaining three requests. The contents did not establish whether the traffic originated from delayed earlier work or an unsolicited response. Turn isolation is therefore useful independently of localization. Explicit high media resolution changed reported image-token count and helped on this small sample, but still missed five cases. Pixel units, even with the dimensions given, did not repair localization. The crop experiment is a second pass over model proposals, so it does not estimate the performance of an independent first-pass tile model. The image-to-action geometry remains host-projected. Tests and a real moved-window rejection exercise the mapping and its limits, while the available display was a single 1920×1080 output. Physical mixed-DPI and negative multi-monitor offsets remain open.

Official Google documentation names gemini-3.8-flash and gemini-3.5-flash-lite as supported desktop Computer Use models. The authenticated probe recorded three non-dispatched Flash-Lite responses on owned synthetic screens: one correct click proposal, one abstention on a missing target, and one abstention on duplicate controls. The 3.8 Flash interaction attempts returned two HTTP 503 errors and one timeout. This verifies the Flash-Lite native tool route on this project and leaves 3.8 Flash native-tool performance unavailable. The separate physical experiment used the existing structured-box Gemini adapter and broker; none of the official Computer Use proposals went to an action handler. The Kaggle task used its image-and-text prompt wrapper. Native Google Computer Use through the Kaggle proxy was not established. [Google Computer Use](https://aistudio.google.com/docs/computer-use) · [Flash-Lite model and prices](https://aistudio.google.com/docs/models/gemini-3.5-flash-lite) · [Kaggle Benchmarks](https://www.kaggle.com/docs/benchmarks)

## Candidate recovery and architecture

The new local review inventory combines the legacy rounded/surface detector, two connectivities over local color-contrast edges, and Windows WinRT OCR word and adjacent word-group geometry. It merges close overlaps, retains modality provenance, bounds responses, and reports OCR availability and truncation. The OCR wrapper emits no recognized text and keeps no frame pixels between requests. The new CLI can process a stream of supplied, bound images with its OCR engine warm. Each response still covers a single image digest. The native-scale measurement scans fixed overlapping tiles without target labels, projects back to the source coordinates, and evaluates only afterward. It cannot authorize input.

| Development cohort | Native old recall at IoU ≥ .5 | Native expanded recall | First 128 expanded regions |
| --- | ---: | ---: | ---: |
| 32 Windows pilot screens | 8/32 | **18/32** | 8/32 |
| Eight disjoint Windows screenshots | 1/8 | **5/8** | 0/8 |

The previous resized 32-screen detector yielded 1/32. Native scale alone raised the old detector to 8/32. Expansion improved text coverage from 5/16 to 8/16 and icon coverage from 3/16 to 10/16 on the same native pilot. On the fresh set it improved text from 1/4 to 2/4 and icons from 0/4 to 3/4. Wilson 95% intervals for expanded unpruned recall were 39.3–71.8% and 30.6–86.3%. Median expanded inventory sizes were 840 and 935 distinct regions per screen. The 128-region spatial shortlist is a separate query-independent diagnostic, not the union score. It shows that flooding the model with regions is not the solution.

The current bounded execution chain remains G7 scope and graph → G2/G3 structured route where identity is available → existing local visual OCR or an explicitly configured visual provider → exact frame, target and approval verification → dispatch → an independent witness. The expanded inventory can contribute in review while structured native identity and existing physical verification remain authoritative. A defensible next gate is query-aware local pruning and bounded native regions anchored by native structure, fresh OCR, or a reviewed coarse visual proposal. Keep a direct model route for missing local geometry. Candidates, provider confidence, and classifiers cannot authorize dispatch by themselves. Verify the full frame again before action and never repeat uncertain effects.

The existing production routes are preserved. The optional `inventory_review: true` request on `--visual-locate` first attempts strict UIA discovery and, with capture approval, performs one local inventory on a fresh window frame when UIA cannot resolve the target. These changes do not switch on a model cascade, change the click-capable detector, expose OCR transcripts, or add a default network dependency. The previous Luna → Decision 2 → Sol cascade scored 30/32 with two wrong accepts and greater latency than Sol alone. No threshold was tuned against that pilot or the new fresh screenshots. A one-frame detector inventory with poor bounded recall is not an acceptable replacement for direct visual reasoning.

## Physical execution and G5/G7 audit

The guarded fixture used the current production G7 remote visual node and the existing confirmation protocol. Before allowing one click, an independent Win32 oracle checked the fixture process and foreground window, the host digest and review, the same exact action and witness, and whether the proposed center lay inside the known safe control. Normal production authorization and the pre-dispatch frame/capture and outcome checks were exercised. The initial review-only pass denied dispatch. The supervised Flash-Lite cases then produced one verified click in the expected row on each of the initial and moved layouts. The duplicate response incorrectly proposed a target and was declined. The missing target produced no eligible review. An injected window move after review failed the broker's geometry check. All three negative cases recorded zero clicks independently.

The two successful trial wall times were 3.923 s and 3.119 s. Measured perception was 3.192 s and 2.404 s. Broker dispatch was 0.544 and 0.667 ms. The immediate frame recheck took 69.065 and 63.283 ms, and independent visible-witness checks took 172.416 and 171.796 ms. The fixture additionally read its own click counter and row through a separate application message. A correct proposal, a verified physical click, and the observed fixture state are separate evidence. The workflow result did not claim arbitrary task success.

Six Calculator goals verified through separate display readback on the recovery binary. Their dispatch p95 was 13.129 ms against the frozen 10 ms requirement. The G7 local cross-application fixture verified a file-to-browser transfer and a moved native visual skill click with zero inference, and rejected the ambiguous variant. G7 verifies each dependency and effect before completion; its typed workflow and safe checkpoint path coexist with the explicit visual routes. Existing plans choose the native, browser, filesystem, or visual route based on the scoped task. The proved workflow did not automatically replan an uncertain mutation, rank a full desktop inventory with Decision 2, or demonstrate a general agent across unfamiliar applications.

G5 owns voice, explicit microphone consent, streaming and interruption. Independent GUI outcome verification belongs to the broker and G7 workflow. The fixture exercised native and visible outcome evidence, stale rejection and moved-app recovery. It does not establish attended voice or acoustic timing. The physical cohort did not include supervised Notepad, Explorer, custom icon-only clicks, unexpected dialogs, real mixed-DPI monitor transitions, or the full competitive workload. The existing Notepad campaign explicitly requires a disposable CI environment, which was not imitated on the laptop.

The isolated local browser graph passed 5/5 cases with zero outside requests and separate session evidence. The checkpoint suite passed 8/8 cases, observed exactly one fixture mutation and made zero outside requests. These are development scenarios. The final binary also exercised the new opt-in native-first review route. The first attempt exposed a pre-existing omission: UIA observation verified the live process but did not serialize its creation timestamp, which the locator requires. The fix reports the timestamp from the validated handle. The rerun returned 60 candidates from one 674×457 bound frame, with 0 model calls and 0 independent clicks. Capture took 262.269 ms, the inventory took 27.967 ms and the locator reported 373.136 ms end to end. The G7 action route still defaults to its existing execution chain.

| Routing strategy | Verified evidence | Disposition |
| --- | --- | --- |
| Native-only | Calculator 6/6 with state readback | Preserve existing route. Dispatch p95 13.129 ms |
| Sol-only visual | 8/8 on the matched native subset and 31/32 on the prior pilot | Direct review reference. Native subset p95 2.202 s |
| Luna-only visual | Prior pilot 24/32 | No new comparison run and no promotion |
| Local-first with optional remote | Two local fixture clicks and the file-to-browser workflow with zero calls. Two separate scoped Flash-Lite clicks with independent readback | Preserve configurable local and remote routes. No measured paired selective-Sol policy |
| Decision 2-assisted | Historical cascade 30/32 with two incorrect accepts, slower than Sol alone | No production confidence policy or planner change |
| Gemini Live-assisted | Separate review and audio operations. 5/5 synthetic audio on seen labeled-candidate screens and 0/8 strict on fresh public screens | Keep review and voice. No visual execution promotion |

The current research gives no reliable frequency estimates for Sol escalation, hybrid confidence calibration, or Decision 2-assisted routing on unfamiliar workflows. Implementing a default cascade on this evidence would hide unresolved false accepts and add latency.

## Latency and expenditure

The expanded pilot's warmed per-tile wall p50/p95/p99 was 11.502/22.445/28.009 ms. The first tile was 37.760 ms. Per-screen Rust stage p95 totals were about 103.2 ms decode, 308.9 ms shape, and 419.7 ms OCR across tiles, with complete expanded-inventory p50/p95/p99 of 407.8/755.9/779.3 ms. Full benchmark wall includes both collectors and Python image preparation. The architecture needs selective native region work and tightly invalidated reuse rather than repeatedly scanning every tile. The evidence does not justify raising the 250 ms perception requirement. As a future product service objective, measure configured remote fallback separately against its own interactive deadline and permit users to cancel it. The frozen 250 ms requirement remains in force for qualification.

The matching-wire encoder now applies the exact PNG Sub stream in compiled Pillow operations for the research preparation pass. An offline regression reproduced all sixteen previously submitted JPEG hashes, dimensions, and quality choices while eliminating the Python byte loop. Its timing evidence is independent of provider generation and does not alter the Rust production transport contract. On this machine, the resized preparation median fell from 1,679.983 to 552.452 ms and p95 from 2,872.920 to 1,669.864 ms. [Gemini Live WebSocket fields](https://aistudio.google.com/api-reference/live)

The initial and corrected Kaggle batches consumed $0.20 and $0.22 of account inference credits respectively. Available daily allowance was $6.00 before the experiment and $5.58 afterward. Available monthly allowance changed from $93.97 to $93.55. The matched task exercised the existing approved private pilot dataset. No Kaggle upload of the disjoint cohort was performed. Local Google calls used the user's confirmed billing-disabled project. No personal paid requests were made. Kaggle task logs expose aggregate account credits and wall time, without verified token-by-token attribution for the hosted runs. [Corrected Kaggle task](https://www.kaggle.com/benchmarks/tasks/sampathk150/opendive-g4-matched-wire-strict/1)

At the published Flash-Lite standard rates of $0.30 input and $2.50 output per million tokens, the two verified fixture actions reported 2,452 input and 130 output tokens in total. The commercial equivalent is approximately **$0.53, $5.30, and $53.03** per 1,000, 10,000, and 100,000 actions if each action had the same remote call mix and success rate as those two accepted examples. The estimate excludes blocked attempts, any additional provider-reported thinking outside the adapter counts, hosted Sol, and execution. For a local-first deployment multiply the remote component by its measured remote-routing fraction and account for retries separately. The mixed two-route fixtures do not establish a production routing fraction or a reliable production cost guarantee. [Flash-Lite pricing](https://aistudio.google.com/docs/models/gemini-3.5-flash-lite)

## Reproduction and remaining work

The final all-features Windows release passed 256 Rust tests with 11 ignored and 30 Python tests using the existing `.routing-venv`. The release executable SHA-256 is `5155e9547876060293360f76ce4b208f0373983b0b55e0420be0f1a9f82303c1`. The scope and stale-action physical runs preceded the additive UIA timestamp repair. The native-first fallback was revalidated with the final executable.

Run from the isolated research branch with the existing build tools and Windows SDK. Use the existing private hosted pilot dataset without re-uploading it, and the unchanged upstream public license for local fresh screens. The branch preserves all prior trials, frozen inputs, scoring, gates, and deployed execution policies. It does not replace the preferred provider or promote G4. The missing proof is reliable bounded review selection on fresh screens, controlled real DPI and multi-display coverage, a larger supervised safety and action cohort, and complete frozen qualification. Full ScreenSpot-Pro and Windows Agent Arena remain deferred.

```powershell
cargo test --release --target x86_64-pc-windows-msvc --all-features --locked --offline
cargo build --release --target x86_64-pc-windows-msvc --all-features --locked --offline
python -B tools/test_g4_matched_transport.py
python -B tools/g4_native_inventory_recall.py OPENDIVE_EXE PILOT_MANIFEST native-pilot-recall.jsonl
python -B tools/g4_matched_transport.py gemini-4-live PILOT_DIRECTORY gemini-4-live-wire.jsonl --confirmed-free-project
python -B tools/g4_inventory_fixture.py OPENDIVE_EXE OWNED_FIXTURE inventory-fixture-verified.json
python -B tools/g4_hosted_matched_wire.py kaggle-wire-strict-task.py --explicit-schema
python -B tools/g4_native_computer_use_probe.py native-computer-use-proposals.jsonl --confirmed-free-project
python -B tools/g4_supervised_fixture.py OPENDIVE_EXE OWNED_FIXTURE supervised-dry.jsonl --case initial --model gemini-3.5-flash-lite --confirmed-free-project
python -B tools/summarize_g4_recovery.py EVIDENCE_DIRECTORY PILOT_MANIFEST
```

The fixture click flag is restricted to an explicitly authorized session on the disposable native target. The runner still checks independent geometry and accepts only the exact frame-bound broker prompt. Public input manifests, raw predictions, hashes, local fixture readings, and measured latency are preserved in the companion evidence directory. Native probe artifacts contain proposals only and no tool results indicating execution.
