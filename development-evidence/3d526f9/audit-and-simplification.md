# Decision-layer development and re-audit evidence

Source revision `3d526f939518670421fa7dedce38f8e5b25b7a87`. Baseline `e36bd2373d6f85d8db7cfc6a3323501ecdcbbe75`. This engineering bundle records a partial implementation. The sealed Milestone 1 evaluation remains unopened. [Exact Linux and Windows development CI](https://github.com/sampathkumar-co/OpenDive-CUA/actions/runs/51057074609)

## Windows witnesses

| Development case | Outcome | Reviews | Calls | Reported tokens | Wall time |
| --- | --- | ---: | ---: | ---: | ---: |
| Scoped edit with hosted default profile, preceding revision a5a0878 | Verified exact value and exactly one edit event | 5 | 2 | 962 | 8.526 s |
| Same edit with the opt-in structured profile, preceding revision a5a0878 | Blocked after malformed semantic proposal. No edit. | 5 | 2 | 953 | 8.469 s |
| Installed Character Map label, hosted default profile, preceding revision a5a0878 | Verified against an independent UIA client | 8 | 3 | 1,268 | 6.829 s |
| Workspace existence and browser status, hosted default profile, preceding revision a5a0878 | Both requirements verified | 12 | 3 | 1,338 | 15.496 s |
| Workspace-to-form copy, hosted default profile, preceding revision a5a0878 | First request returned HTTP 503. No page mutation or workspace change. | 1 | 1 | Unreported | 1.254 s |
| Same isolated edit under strict and scoped approval, exact 3d526f9 | Both objectives verified. One edit event each. | 7 / 5 | 2 / 2 controlled | Simulated token counts | See raw evidence |
| Scoped denial, exact 3d526f9 | Blocked. Unchanged UIA value and empty edit log. | 5 | 2 controlled | Simulated token counts | See raw evidence |

Observed wall time includes the harness and process overhead. Approval counts include consent to observation and disclosure when applicable. The authorized Gemini Flash-Lite endpoint was billing-disabled, so the estimated incurred inference cost is $0. The report includes provider-reported token counts and leaves usage unreported where the provider supplied none. No billing statement was available.

The visual fallback used a controlled text provider and Windows native OCR. A window-drawn control produced one click and the exact expected painted witness. Duplicate targets produced zero clicks. The local screenshot stayed on the laptop. Both checkpoint variants passed eight controls. The typed variant kept file contents out of checkpoint metadata, reread the file after restart, used the new text in the browser exactly once, rejected a missing source and rejected reuse of a consumed checkpoint.

### Hosted revalidation on 3d526f9

| Default-profile objective | Outcome | Reviews | Calls | Reported tokens | Wall time |
| --- | --- | ---: | ---: | ---: | ---: |
| Scoped native edit | Verified | 5 | 2 | 936 | 10.246 s |
| Installed Character Map read | Verified | 8 | 3 | 1,295 | 8.504 s |
| Workspace-to-browser copy | Verified | 8 | 3 | 1,379 | 14.162 s |
| Workspace existence and browser status | Partial after HTTP 503. No mutation. | 8 | 2 | 445 | 11.099 s |

Three of four fresh hosted objectives fully verified. The copy witness recorded exactly one page-side value, and the source text was absent from the provider payloads. The failed response reported no token usage. Both controlled native review modes validated the same objective, and the scoped denial produced zero edits.

A separate controlled recovery trial injected HTTP 503 before any browser action. One approved refresh and retry produced the independently verified browser status. It took 10.158 seconds, two hosted responses with 846 reported tokens, and one injected response. The page mutation witness remained empty.

## Follow-up findings

| Finding | Changes and independent evidence | Remaining work |
| --- | --- | --- |
| D5 | Optional native grants bind exact application identity, process creation, target UIA identity, objective requirement and planned effect. A fresh identity and value are checked before dispatch and at final verification. The browser binding also rechecks the reviewed selector. Native strict/scoped parity and denial were witnessed on Windows. | The existing broker protocol binds review frames to the supervised session and retains CLI compatibility. Independent human authentication for arbitrary callers and a universal grant across multiple surfaces remain open. |
| D6 | Browser, native, discovery and research response types can use provider-aware schemas through the existing client. Typed validation, approved pre-effect retries and objective-wide budgets remain active. Experimental schemas omit the premature satisfied option and preserve rejection of malformed contracts. | Gemini occasionally emitted abstentions, missing goal lists and premature success. The cross-surface schema profile remains opt-in. The established acceptance and indexed workflow schema settings stay in force. Full provider-wide rollout and equivalent hosted semantics remain open. |
| D7 | Native visual effects enter the existing scheduler and bind an independently observed result to the original reviewed clause. Typed filesystem text can be recovered and passed to an approved browser target. Dependency, changed-source, denied-write and conditioned-branch controls were run. | A single shared planning loop covering all native/visual/cross-application dependencies and general learned workflow replay remains open. |
| D8 | Native strict review and scoped review now use the same requirement and effect verification. Strict review retains exact mutation approval. Scoped review reduced the witnessed edit from seven prompts to five. | Multi-surface grants and regular native reads still have specialized review paths. |
| D13 | The prior exact image and destination review, objective-wide visual budget and upload policy remain in force. The painted-window trial used no remote image. | This work did not unify the live voice and remote planner visual grant paths or conduct a hosted screenshot upload. |

## Simplification and retained paths

| Measure | e36bd23 | 3d526f9 |
| --- | ---: | ---: |
| Tracked Rust lines in src | 27,919 | 28,214 |
| Tracked C/C++ lines in src | 2,762 | 2,762 |
| Tracked Python lines in tools | 26,806 | 26,819 |
| Shared hosted text provider clients | 1 | 1 |
| Shared graph schedulers | 1 | 1 |
| Fully retired production planning lifecycles in this revision | 0 | 0 |

Counts are physical lines of tracked files of the listed types. The old direct native-to-visual fallback dispatch was replaced with one stage in the shared scheduler. Duplicate native and browser requirement matching now uses one binding function, and native, browser and research reuse the same bounded planning retry classification. Separate native and browser replanning loops remain for surface observations and action verification. Legacy operator entry points retain supported callers. Existing learning paths and recovery primitives remain in use pending equivalent shared coverage. The implementation increased source size and did not complete the requested architectural consolidation.

The unchanged 250 ms cancellation requirement and historical failed runs at 319.575 and 404.494 ms remain recorded on the development evidence branch. Development CI is separate from qualification. The original 74 requirements, historical results and sealed cohorts were left intact.

The exact Windows Rust suite passed 301 tests with 11 ignored. In an isolated 20-trial rerun, worker supervisor cancellation measured 8.020 ms p95. This was a development check of the existing requirement.

## Reproducing the development controls

Run the following at the pinned source revision with the release executable and the browser Python environment used for the development fixtures.

```text
cargo test --locked --all-features
cargo test --locked --all-features --lib worker::tests::active_worker_cancellation_and_deadline -- --nocapture
python tools/g7/workflow_checkpoint.py <binary> <fresh-evidence-dir> --coordinated --typed-input
python tools/decision_workflow_regression.py <binary> <fresh-evidence-dir> --browser-python <python>
```

The local raw archive includes the separate UIA, edit-log, painted-window and hosted replay harnesses, along with failed and successful development receipts. The hosted harnesses reference the authorized provider credential through the existing environment and never store it in the archive. The browser and native tests used disposable pages, cache directories and application windows.

## Exact revision CI and release artifacts

The Windows and Linux development CI jobs both passed for 3d526f9. Qualification jobs stayed skipped. The portable ZIP member hashes and manifest revision verified, and the extracted executable matched the manifest hash. The CI-built executable passed the owned visual positive and ambiguity controls and all eight typed checkpoint controls on the laptop. A strict denial after requirement approval also produced zero edits on the local release build. The unsigned installer was built and hashed. [CI artifacts and logs](https://github.com/sampathkumar-co/OpenDive-CUA/actions/runs/51057074609)
