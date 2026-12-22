# OpenDive decision-layer development checkpoint

The baseline was ed23a7824edbbf2f1711c6f0536ca00806871892. The development implementation is af5754580846a18a990c22b382d86dd8a71755d9 on dev/unified-decision-layer. This checkpoint has no Milestone 1 qualification status. The original requirements, historical failures, holdouts and sealed materials remain in their existing evaluator records.

## Audit findings

| Finding | Status | Change and evidence |
| --- | --- | --- |
| D1. Completion contract | Resolved in the Workbench workspace path | The pinned baseline reported a correctly scoped model-planned existence check as partial. The development path binds actions to separately reviewed original requirements and credits them after fresh readback. Deterministic and modeled checks return the same verified answer. Both use the coordinator ledger. See src/adaptive.rs and the permanent protocol regression. |
| D2. Workspace capability | Resolved for the audited read restriction | The normal workspace path can read existing root files, report directory contents and existence, and create new scoped files or directories. Existing-file replacement has no general filesystem broker primitive in this path. The fixture independently checks the original file and the new file bytes. The denied write leaves the workspace unchanged. See src/adaptive.rs, src/skills.rs and src/planner.rs. |
| D3. Exact English routing | Resolved for the reproduced workspace paraphrase | The literal request remains zero-call. The paraphrase reaches bounded planning with explicit cloud permission. It stays blocked in the offline control when local grammar cannot establish scope and meaning. See src/adaptive.rs and the protocol regression. |
| D4. Invisible approval formatting | Resolved in common JSON rendering | Zero-width characters, joiners, variation selectors and supplemented formatting characters are rendered visibly with round-trip JSON escaping. Script text and legitimate joiners stay usable. See src/approval.rs and its Unicode rendering test. |
| D5. Approval trust boundary | Partial | Workbench v2 uses a private child pipe and binds the response to a session, request ID, prompt, and attached image digest. Explicit programmatic v1 remains available to existing supervised scripts. Pipe ownership still represents the authorizing principal. There is no independent attestation that a human clicked. See src/approval.rs and tools/operator_app.py. |
| D6. Model communication | Partial | The existing provider-aware acceptance schema and separately approved one-repair limit are preserved. The protocol tests exercise a repaired typed response, an HTTP 429 that stops after one request, and semantic rejection of a target the user did not name. The shared transport rejects incomplete replies. Other planner envelopes still use their existing modes. See src/planner.rs, src/worker.rs and src/adaptive/coordinator.rs. |
| D7. Objective representation | Partial | The same acceptance ledger covers multiple workspace requirements and a scoped file-to-browser transfer. The existing typed graph scheduler retains dependencies and conditions. General conditional natural-language planning, reusable typed intermediate values across all adapters, and restart/replan migration remain open. See src/adaptive.rs, src/adaptive/coordinator.rs and src/adaptive/goal_agent.rs. |
| D8. Approval burden | Partial | Reviewed exact workspace read bindings authorize the named reads and their fresh readback. Writes still get separate exact consent. Local inventory, provider disclosure and contract review remain distinct decisions. Browser and native approval consolidation remains open. See src/adaptive.rs. |
| D9. Escalation token units | Partial | The reserve calculation now names and documents the conservative one-token-per-UTF-8-byte fallback and framing allowance. Provider-reported token usage still checks the eventual ceiling. Tokenizer calibration and one objective-wide cost and token ledger remain open. See src/planner.rs. |
| D10. Duplicate legacy HTTP client | Resolved in Rust text planning | The original CLI and local workspace voice planner share the configured provider request and response handling. Their exact outbound consent identifies the configured destination. Existing voice action validation remains in force. Gemini Live keeps its distinct streaming transport. See src/planner.rs and src/main.rs. |
| D11. Action classification duplication | Resolved for the audited lists | One exhaustive action catalogue is used for desktop classification, mutation and persistent broker eligibility. Both copied persistent worker eligibility lists were removed. Platform eligibility and the disabled legacy launch case were preserved. See src/engine.rs and src/worker.rs. |
| D12. Linux stdin buffering | Resolved for Workbench objective frames | Initial requests and replies use one bounded, cancellable frame reader. Linux no longer mixes buffered reads with raw polling on the Workbench command pipe. The CI harness exercises the production protocol in both OS jobs. See src/approval.rs and src/adaptive.rs. |
| D13. Visual upload review and budget | Partial | Workbench v2 renders the exact proposed PNG and verifies its digest before making approval available. Approved planner image uploads consume the same call budget where an objective owns the cancellation state. The legacy supervised desktop session still uses its metadata protocol. There is no verified hosted image upload or voice/visual end-to-end qualification in this checkpoint. See src/approval.rs, src/perception_provider.rs, src/desktop_session.rs and tools/operator_app.py. |
| D14. Desktop observation verification | Partial | Desktop inventory now exposes completeness, identity and effect separately. Internal inventory consumers use the completeness field. The legacy verified flag remains for existing callers while other consumers are migrated. See src/desktop.rs, src/linux_atspi.rs and src/adaptive.rs. |

## Simplification inventory

Counts use Git-tracked newline-delimited source at both revisions. Rust includes embedded tests in src. C and C++ include tracked non-tools and non-tests sources and headers. Python includes tools and its fixtures.

| Measure | ed23a78 | af57545 |
| --- | ---: | ---: |
| Rust source files | 56 | 56 |
| Rust source lines | 26,737 | 27,024 |
| C and C++ source and header lines | 3,295 | 3,295 |
| Python tooling files | 168 | 169 |
| Python tooling lines | 25,787 | 26,121 |
| Rust text provider HTTP clients | 2 | 1 |
| Copied persistent action eligibility lists | 2 | 0 |
| Workflow planning request types added | 0 | 0 |
| Production routes or modules retired | 0 | 0 |

The existing workflow proposal and workspace skill-query envelopes were extended. No new inference client or orchestration module was introduced. The narrowing of hard-coded classification and transport duplication is demonstrated. Overall lifecycle simplification and legacy route retirement are still open. Existing CLI, voice, native, visual, discovery, research, and structured workflow entry points remain reachable for their current callers. There is no verified dead production module removed in this checkpoint.

The permanent development harness is tools/workbench_objective_regression.py. It uses only synthetic workspace files, a loopback planner, disposable Chromium, and an independent loopback page witness. It checks target mismatches, omitted requirements, denied writes and transfers, a corrupt provider reply, and quota behavior. The fixture provider injects accounting tokens for assertions. They do not represent hosted consumption.

## Qualification boundary

The development-only GitHub Actions run is 51031844234. Its G0 jobs were skipped. The implementation and test harness are on the development branch. Do not hand this checkpoint to the independent evaluator until the remaining decision-layer integration and Windows surface validation are demonstrated.

## Observed results and artifacts

The unchanged baseline reproduced D1–D3 on the laptop. The deterministic existence request verified, the model verified the same action and reported the objective as partial, the offline paraphrase blocked, and the model-planned read and create were rejected before dispatch.

| Run | Verified positive objectives | Expected controls | Observed accounting |
| --- | ---: | ---: | --- |
| Windows controlled Workbench | 7/7 | 7/7 blocked | 27 simulated calls, with 910 fixture tokens reported by 26 simulated responses and one quota refusal |
| Linux CI controlled Workbench | 7/7 | 7/7 blocked | Same synthetic cohort |
| Windows CI controlled Workbench | 7/7 | 7/7 blocked | Same synthetic cohort |
| Windows hosted Flash-Lite workspace | 3/3 | Denied write blocked | 8 calls, 3,145 input and 260 output tokens |
| Owned native Windows application | 1/1 | Incomplete evidence blocked | Synthetic loopback planner |

The controlled Windows run observed zero false completions and zero unauthorized mutations. One malformed acceptance reply was repaired in one attempt. The hosted acceptance responses were schema-valid on the first attempt in 4/4 cases. Hosted positive objectives had a median elapsed time of 3.695 seconds. Their free-tier estimate is $0.00 and their paid-list-rate equivalent is $0.0015935. The controlled positive median was 1.404 seconds on the laptop. Load and provider conditions differed between samples. [Google's Flash-Lite pricing](https://aistudio.google.com/docs/pricing#gemini-3.5-flash-lite)

Windows and Linux CI passed on the exact development source. The laptop passed 296 Rust tests with 11 ignored in the serial run and passed nine Workbench tests. Two earlier parallel laptop runs failed the existing cancellation latency check, with p95 of 320 ms and 404 ms against the 250 ms limit. The same case passed in isolation at 107 ms p95. The original threshold and both failed results are retained. A local visual preview probe displayed the exact synthetic PNG pixels and rejected a digest mismatch without using a provider.

The laptop executable, its verified portable archive, the CI portable archive and the unsigned CI installer are bundled separately. The laptop and CI executables have different hashes and are identified separately. CI verified the package manifest against the exact source and the downloaded CI executable hash matches the corresponding protocol run. Installation and uninstallation were not performed on the laptop.

The matrix and metrics are suitable for development review. General plan–act–observe–verify–replan integration, the complete inference budget, and broad native, visual, learning and recovery qualification remain incomplete. The sealed pilot and campaign were not accessed or run.
