## Public transfer replay

This branch reuses the 50 published selectors and goals from df912108, without changing their input file. The separate replay protocol in replay.json overrides the historical executor, verifier and repetition count. The original frozen test remains on research/g2-generalization-holdout-v1. Results here measure engineering progress on known tasks. They cannot establish hidden generalization or satisfy G1. Consult the score job and per-application JSONL files. An infrastructure job can succeed with zero verified tasks.

## Historical protocol

# G2 transfer holdout v1

Frozen executor: 270ffa2628f2de647d36fcb238ba4e38f35e792d. The manifest fixes 50 goals in ten applications not used in previous scored development campaigns. This is a self-authored transfer test, not a genuinely secret independent holdout. No tuning of executor or goals after outcomes. Every unsupported, unavailable, ambiguous, timed out, or unverified task is a failure. External launch is test setup, not a verified production activation. No fixture tasks count. One repetition per goal; separate from formal G2 150-trial requirement. Independent oracle is a separate client reading the same platform UIA provider; it is not an independent application-internal oracle. All apps run on disposable Windows Server 2022, not the user's laptop. System utilities are limited to navigation/selection and observation; no setting changes are submitted. ISE text is never executed. No personal data. Read-only goals reported separately from mutations. No claim of comprehensive side-effect monitoring or zero stale-selector unsafe actions from this test. Results are retained even when below targets. New tests must use a new manifest and branch if the executor is modified.
