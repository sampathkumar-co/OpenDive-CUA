# Final qualification campaign

The release campaign starts at `e5a04906d5598b6597bf15327eb05f211000c6fd`. All checks use the original `gates/contract-v1.json`. GitHub now runs the existing build collector and G0 verifier with that contract. A blocked gate keeps its missing evidence and dependency list. Failed development measurements remain separate from exact-revision qualification evidence.

## Durable workflow checkpoint

Use an explicit dependency graph and run `adaptive --workflow WORKSPACE CACHE REQUEST --pause-before NODE CHECKPOINT`. The broker verifies the unconditional filesystem-only prefix before creating an exclusive, synced checkpoint at the selected path. The record contains the exact request digest, workspace/cache identity digest and boundary node. It contains no task text, parameters, cookies, screenshots, coordinates, or permission. The prefix runs with model planning and skill writes disabled.

Run `adaptive --workflow WORKSPACE CACHE REQUEST --resume CHECKPOINT` against the unchanged request and the same workspace/cache identities. The broker asks again for consent, creates a durable single-use claim, and revalidates the prefix before the first subsequent action. A changed request, absent target, denial or existing claim stops the run. A claim remains consumed after interruption. Browser, desktop, visual and already-attempted mutations cannot appear in a resumable prefix. An interrupted in-flight effect has no automatic resumption token. That boundary deliberately limits recovery scope while retaining verified, separately authorized continuation.

The development fixture tests eight cases using a real Chromium page and an independent input-event ledger. Exactly one approved fill occurs across pause, request change, denial, stale observation, verified resume and repeated-resume attempts.

## G4 Kaggle forensic inspection

The source directory `evidence/g4-kaggle-disjoint-261219/` was opened read-only. A small Git archive under `research/g4_accuracy/archive-261219/` preserves predictions, oracle manifest, original summary, seal and the original post-hoc audit. The original image archive stays in its original directory. Run `research/g4_accuracy/audit_archived_run.py ARCHIVE --output NEW.json` to reproduce the forensic analysis without inference.

| Observation | Count or measurement |
|---|---:|
| Strict score | 0/200 |
| Strict response invalidity | 197/200 |
| Single Markdown fence | 197/200 |
| Post-hoc boxes correct | 74/200 |
| Post-hoc target centers inside reference box | 115/200 |
| Center inside with IoU below 0.5 | 41/200 |
| Counterfactual axis swap, correct boxes | 42/200 |
| Counterfactual axis swap, correct centers | 91/200 |
| Perception p95 | 12,824.811 ms |
| API p95 | 12,822.418 ms |
| Input and output tokens | 242,072 and 105,475 |

The model's output wrapper explains most strict rejections. The large remaining localization gap after forensic parsing rules out wrapper removal as a sufficient fix. The alternative coordinate order scored worse and is not deployed. The archive contains target-present cases, leaving absent-target rejection unexplored. Compare response contracts and use predeclared new development images for geometry, smaller candidates and cost tests. Keep the preserved holdout out of model selection.

The production Gemini adapter supports opt-in explicit JSON schema alongside its existing JSON MIME request. The runtime still validates boxed coordinates, target identity and the exact frame under the existing strict proposal parser. The local request-construction test uses generated development pixels. It establishes transport configuration, not hosted-model compatibility or an accuracy result. [Gemini structured outputs](https://ai.google.dev/gemini-api/docs/structured-output)

## Host and installer evaluation

`tools/g8_soak.py` exercises the real workbench with controlled workspace tasks, per-action approvals and periodic cancellation. It records sampled process-tree working set and CPU, observed uptime, task outcomes, observer gaps and the exact binary hash. It keeps model traffic and history disabled and uses no new packages. The workbench schedules broker event polling only while a broker is live. The harness runs a hidden development workbench. Its resource outputs are labeled as development evidence. An interrupted sample series cannot be counted as eight continuous hours.

Unsigned install, upgrade and removal continue through the existing hosted installer fixture. Authenticode signing requires a legitimate authorized publisher identity. The campaign supplies no signing identity. Signing instructions remain in `docs/recovery/G678-workbench.md`.

## G9 preparation

The draft `research/g9/candidate-tasks.json` nominates 100 task variants across 20 workflow shapes with three repeats for each product. Each case requires a prepared initial snapshot, an independently reviewed oracle and a fixed timeout. Freeze actual fixture content and the model-control comparison before collecting observations. Counterbalance product order by task and repetition. Retain refusals, timeouts, independently verified outcomes, privacy incidents, exact elapsed time, and observed usage or unknown values. Preserve raw traces. The analyzer refuses a draft or incomplete pairs, substitutes the task timeout for unsuccessful runs, and resamples by task.

OpenAI advertises Windows availability. The laptop's read-only UI check found ChatGPT-named processes but no exact Skydive launch control in the inspected accessible window. No entitled, quota-authorized Skydive session or controlled model pairing was demonstrated. There were zero matched product observations. Access must be verified before freezing or running the candidate campaign. [OpenAI Skydive availability](https://openai.com/index/meet-skydive/) [Skydive usage and setup](https://help.openai.com/en/articles/20001745-using-skydive-on-mac-and-windows)
