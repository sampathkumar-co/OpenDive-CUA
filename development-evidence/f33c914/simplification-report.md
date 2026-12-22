# OpenDive shared workflow development evidence

Implementation revision f33c91493796123e6d3e99d864a5a6e494257d20 on the development branch, starting from af5754580846a18a990c22b382d86dd8a71755d9. [Development CI](https://github.com/sampathkumar-co/OpenDive-CUA/actions/runs/51043100162)

## Architectural changes

Ordered local and reviewed model-decomposed workflows now lower into the dependency graph executor. The ordered workflow runner no longer owns a separate execution loop. Its existing events remain available to clients. A reviewed ordered plan in Workbench must cover the original instruction, and each stage uses the same scoped goal dispatcher as an ordinary objective. A stage with unverified requirements cannot release a dependent operation.

The scheduler distinguishes Boolean evidence from workspace text. A browser fill may consume only a declared text dependency. The runtime compares workspace identity and freshly rereads the source after destination approval. The combined transfer action uses these same reader and fill functions. Migrated native, browser, visual input, and file-output paths share mutation dispatch and receipt handling. An error or cancellation after dispatch leaves an uncertain outcome until the effect has been verified.

Retired production paths include the separate ordered workflow executor, the unused operator-task alias, Windows thread enumeration and reopening by ID, and duplicate mutation bookkeeping at the migrated call sites. Operator-route and operator-goal remain for existing CLI and development-tool callers. Native and browser planners retain specialized scope discovery and fresh-state checks. The visual session retains its supervised broker and local OCR fallback. The persistent skill store and single-use checkpoint store remain authoritative for their existing callers.

## Audit findings

| Finding | Status | Evidence and limits |
| --- | --- | --- |
| D5. Approval trust | Partial | Workbench checks the private session, monotonic request ID, exact prompt, and image digest before enabling replies. The child independently checks the returned review. This proves channel and review binding. Legacy console and explicit programmatic approvals still lack independent human attestation. |
| D6. Model communication | Partial | Previous structured acceptance and bounded repair were preserved. Budget overruns stop further objective inference. A controlled multi-scope plan completed in three calls. Hosted Flash-Lite abstained on the objective and on one clarification. The explicitly scoped paraphrase received HTTP 503. No effect occurred on these hosted attempts. |
| D7. Objective representation | Partial | The shared graph scheduler uses typed workspace text, Boolean conditions, dependency validation, and independent receipts. Ordered reuse and single-use restart were exercised. Generic hosted decomposition and arbitrary typed transfers among native, browser and visual stages remain open. |
| D8. Approval burden | Partial | Exact browser navigation and bounded local inspection share one review. Provider disclosure, input and outcome review remain separate. Native and legacy session approval consolidation remains open. |
| D9. Objective inference budget | Addressed for configured profiles | The objective ledger checks call, token and estimated-cost reserves before text and remote vision inference. Provider-reported usage is checked against the configured envelope. Failed or unmetered requests retain reservations. Local image inference consumes call allowance, and cache hits do not. A budget estimates token costs using configured rates. |
| D13. Visual review | Partial | Workbench binds the exact image digest and session to approval. Remote vision uses the objective ledger. No hosted image was transmitted during tests. The supervised legacy desktop-session transport retains its separate approval protocol. |
| D14. Observation verification | Addressed in broker validation | One-shot and persistent brokers check inventory completeness as an observation, separately from action effect verification and process identity. The legacy observation flag is retained for compatibility. |

The optional Workbench objective inference budget or OPENDIVE_OBJECTIVE_INFERENCE_BUDGET environment setting specifies max_tokens, max_microusd, a text profile, and an optional vision profile. Request profiles specify input_tokens, output_tokens, input_microusd_per_million and output_microusd_per_million. With the optional budget absent, the existing call limits apply.

## Windows observations

| Development check | Actual result |
| --- | --- |
| Full Rust suite in parallel | 296 passed, 11 ignored, zero failed |
| Cancellation, 250 ms p95 threshold | Preserved failures at 319.575 ms and 404.494 ms. First post-change parallel result 59.613 ms. Final parallel result 14.588 ms across 20 trials. |
| Workbench UI | Nine tests passed |
| Actual installed Character Map | Independent UI Automation and OpenDive read the exact Font label. The before and after observations matched, and there were zero effects. |
| Local visual broker on Character Map | Unique OCR proposal for the visible Font label. The absent label produced no match. No upload or input. |
| Typed workflow development regression | Eight cases passed, including a witnessed conditional fill, a fully verified model-planned multi-scope read, four no-write controls, and two budget-stopped provider paths |
| Ordered workflow learning and compatibility | 12/12, including warm reuse, no raw fixture data retained in learned recipes, and no outside-origin requests |
| Coordinated restart | 8/8. One permitted mutation, with stale state, changed requests and reused checkpoints refused. |
| Hosted Flash-Lite | 0/3 completed. Two abstentions, one HTTP 503, and zero mutations. The two metered replies reported 620 input and 12 output tokens. |

The cancellation change keeps job attachment before resume. It replaces the synchronous system-wide thread snapshot with the pinned primary-thread handle supplied by the child process, and checks cancellation before resume. This removes a measurable startup bottleneck. The timing threshold and the earlier failed trials are unchanged.

The implementation is a development revision. Reliable hosted workflow decomposition and complete migration of native and visual replanning, approvals and recovery remain unproven. No request was made to qualify this revision, and no sealed evaluation case was accessed or executed.

## Source inventory

Counts use the same tracked-file line-count method as the previous report. Rust source went from 27,024 to 27,312 lines, native C and C++ stayed at 3,295, and Python tooling went from 26,121 to 26,346 lines. One shared workflow executor replaced the two ordered and graph execution bodies. There was no reduction in provider request types or deletion of an execution broker. The source increase includes an inference accounting module, graph values and source checks, and the new protocol regression.

Three additional approval controls rejected a replay, wrong session and altered prompt. A synthetic provider overrun returned a reply over its reserved output envelope. The objective stopped after one provider call with no action dispatched.

Source references include the [shared scheduler and mutation verification](https://github.com/sampathkumar-co/OpenDive-CUA/blob/f33c91493796123e6d3e99d864a5a6e494257d20/src/adaptive/coordinator.rs), [workflow lowering and scoped dispatch](https://github.com/sampathkumar-co/OpenDive-CUA/blob/f33c91493796123e6d3e99d864a5a6e494257d20/src/adaptive.rs), [inference reserve accounting](https://github.com/sampathkumar-co/OpenDive-CUA/blob/f33c91493796123e6d3e99d864a5a6e494257d20/src/planner/budget.rs), [Windows primary thread startup](https://github.com/sampathkumar-co/OpenDive-CUA/blob/f33c91493796123e6d3e99d864a5a6e494257d20/src/windows_job.rs), and [new end-to-end protocol coverage](https://github.com/sampathkumar-co/OpenDive-CUA/blob/f33c91493796123e6d3e99d864a5a6e494257d20/tools/decision_workflow_regression.py).

## Release artifact verification

Linux and Windows development CI passed on f33c91493796123e6d3e99d864a5a6e494257d20. Qualification jobs were skipped. The Windows job built the executable, portable ZIP and unsigned installer. The ZIP manifest and hashes verified against the exact revision, and the enclosed executable matched both Windows CI test receipts. That same executable passed the eight typed workflow checks, nine Workbench tests, installed-app read and local OCR checks on the laptop. The installer was built and hashed. It was not installed on the laptop.
