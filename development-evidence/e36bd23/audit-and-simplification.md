# OpenDive decision-layer engineering evidence

Development revision e36bd2373d6f85d8db7cfc6a3323501ecdcbbe75, based on f33c91493796123e6d3e99d864a5a6e494257d20. This report uses the Claude findings supplied for the earlier revisions, the follow-up D5/D6/D7/D8/D13/N1 findings in the engineering contract, and the ed23a78, af57545 and f33c914 development evidence. [Exact-revision development CI](https://github.com/sampathkumar-co/OpenDive-CUA/actions/runs/51048352449)

## Authorization and physical outcome checks

Strict confirmation remains the default and is exercised by the existing Workbench controls. The optional Review plan once setting binds an exact workspace or single-browser plan to the reviewed session, original instruction and scope. The workspace broker pins the directory identity, checks it again before dispatch, enforces ordered one-use actions and validates the planning destination. The user can cancel at any time. Browser batches bind the reviewed expected effects to fresh, exact selectors. Separate approvals remain for source files outside the document, unsupported browser proposals, destination changes, external visual disclosure, and provider escalation.

| Operation | Strict confirmations | Scoped confirmations | Independent outcome |
| --- | ---: | ---: | --- |
| Deterministic workspace existence | 3 | 1 | Same observed file state, zero model calls |
| Model-assisted workspace existence | 6 | 2 | Same observed file state, two model calls |
| Model-assisted new file | 7 | 2 | Exact new file independently read, two model calls |
| Ordinary browser field edit | 6 | 5 | Same page-side effect. Scoped confirmation also binds the requested outcome to the verified field. |

The physical Workbench UI exercised the same synthetic create operation in both modes, with a separate read of the created file and 70 fixture tokens in each. The Windows probe observed 407 ms strict and 306 ms with scoped review. These are end-to-end observations from a small local cohort. Denial, revocation, destination occupation, and unrelated-target controls did not produce unintended writes. Grounding an unauthorized or ambiguous effect never permits automatic recovery or retry.

## Hosted planning

The existing configurable provider client selects an indexed JSON schema for verified compatible workflow providers. Each indexed stage identifies an offered route and exact source word range. The adapter validates ordering and coverage before translating to the existing typed WorkflowProposal. A legacy gateway can retain its previous format. The indexed response adds a provider wire representation and shares the same application planner and graph executor.

| Five paired Flash-Lite planning cases | Correct decisions | Reported tokens | Median provider latency |
| --- | ---: | ---: | ---: |
| Baseline interface | 4/5 | 1,603 | 1,261 ms |
| Indexed schema | 5/5 | 2,736 | 1,226 ms |

The supported desktop/browser example abstained in the baseline and was covered in the indexed reply. Both formats correctly declined the unsupported conditional case. The paired result measures planning, including correct abstention, separately from complete objectives. The Windows hosted Workbench probe finished the previously blocked filesystem-to-browser objective. It returned the independently verified file existence and live browser status, with no changes to the workspace. It used three hosted calls, 1,324 reported tokens and 14.925 seconds elapsed. The authorized billing-disabled profile has an estimated cost of $0. No actual billing records were inspected.

## Audit matrix

| Finding | Status and evidence |
| --- | --- |
| D1 | Strict and scoped Workbench existence cases completed only after independent readback. Model success alone still cannot complete a requirement. |
| D2 | Approved root reads and new-file writes passed the normal Workbench path and destination-exists control. General overwrite and destructive edits remain outside this scope. |
| D3 | Paraphrased and strict workspace observations passed unchanged. Deterministic existence uses zero model calls. |
| D4 | The existing approval display escaping tests and session-bound review controls still pass. No new grant changes filename display. |
| D5 | Scoped Workbench grants are session, objective, destination and action bound. Revocation blocks dispatch. Existing explicitly supervised compatibility channels remain supported. Native and visual planning do not yet share one grant model. |
| D6 | The provider-aware index schema covers workflow decomposition and preserves acceptance schema/recovery. Hosted paired and end-to-end evidence improved. Other specialized text planning paths retain their current envelopes and recovery. |
| D7 | The scheduler now owns the previously specialized hosted file-to-browser transfer path. Typed browser observations can feed a workspace create with a fresh readback before writing. Generic native and visual choice, data flow and replanning remain partial. |
| D8 | Workspace existence fell from six confirmations to two and creation from seven to two. A browser batch replaces a duplicate confirmation for a reviewed field change. Native and general cross-application objectives still retain their stricter prompts. |
| D9 | Existing objective budgets still deny calls after token or cost reservations are exhausted. A new scoped confirmation does not increase the budget. |
| D10 | Both legacy and indexed workflow profiles and hosted inference use the existing provider client. No provider client was added. |
| D11 | Desktop classification and action preflight remain authoritative. New reviewed plans still require the same policy and target validation. |
| D12 | Linux and Windows Workbench regressions use the existing bounded session frame reader, including a normal cancellation control. |
| D13 | First-screen sharing still shows the exact PNG. An explicitly approved ongoing grant is tied to the verified window, process epoch, crop and active Gemini Live session. It allows at most three changed frames within 60 seconds, with revocation and deduplication. Remote planner vision keeps objective budgets. The optional legacy preview protocol binds replies to the step and exact digest. Controlled voice and visual review tests did not transmit a hosted screenshot. |
| D14 | Scoped action and completion handling preserve the distinction between observation completeness and verified effects. Physical native read and local OCR tests exercise observation-only behavior. |
| N1 | The packaged baseline reproduced two punctuation failures and two ambiguous completions. The Windows replacement protocol passed nine cases, including six verified outcomes and three refused references. Quotation and live-name competition prevent falling back to a shorter ambiguous filename. |

## Architecture and scope

One specialized browser/workspace transfer dispatch path was retired in favor of a scheduled graph stage. Browser-to-workspace typed export reuses existing execution brokers and validates the source again while the destination authorization is pending. Strict and scoped workspace operations share the same worker and readback code. Task and session grants do not form an alternative coordinator. The existing legacy operator-route and operator-goal command adapters and the native and visual replan loops remain. They have supported callers or surface-specific target and recovery behavior whose equivalence to a replacement has not been demonstrated. Existing voice transport, skill store and single-use checkpoint storage retain their distinct responsibilities.

Using the previous tracked-source counting method, Rust increased from 27,312 to 27,919 lines. Native C and C++ remained at 3,295 lines. Python tooling increased from 26,346 to 26,806 lines. There is one provider client before and after. The two workflow response profiles feed one validated planner representation. The generic graph scheduler remains the shared workflow executor. The development work reduced one bypass and redundant confirmations, while adding typed grants, filename binding, schema validation, export and test coverage. It did not retire the remaining standalone native and visual planning loops.

The exact Windows parallel Rust run passed 300 tests with 11 ignored. Cancellation p95 was 15.333 ms against the unchanged 250 ms requirement. Earlier failed trials remain preserved. CI covers strict Workbench compatibility, typed graphs, both planning modes, authorization controls, filename handling, and voice screen authorization.

The remaining hosted breadth, native and visual lifecycle integration, and general cross-application learning and recovery are not yet qualified. The independent evaluator has not been given this development revision for sealed qualification. The original 74 requirements and prior results were preserved.

## Exact packaged revision

Linux and Windows development CI passed on e36bd23 and left qualification jobs skipped. The Windows job produced the executable, portable ZIP and unsigned installer. The ZIP member hashes and revision manifest verified. The packaged executable hash matched the Windows CI workflow receipts. The installer was built and hashed without installation on the laptop.

The packaged Workbench UI independently created the same file in both modes, with 70 fixture tokens per attempt, seven strict confirmations versus two scoped confirmations, and observed elapsed times of 407 ms and 274 ms. The packaged runtime independently verified a native label in the installed Character Map application. A new painted interface produced exactly one independently observed click. The ambiguous variant produced none. A separate two-tab Chromium workflow verified both page receipts and used only the selected local origin. Imported graphs retain a partial overall receipt unless the original intent is separately satisfied.

Hosted revalidation on the packaged executable retained partial completion on HTTP 503 after two valid model responses and a verified existence read. It did not claim success or perform a write. A separate later trial under the same budget fully verified the file and browser outcomes in 20.963 seconds with three calls and 1,320 reported tokens. The first packaged trial is preserved alongside the successful trial. The authorized billing-disabled estimate is $0. These results demonstrate the supported path and expose provider availability as a continuing reliability limit.
