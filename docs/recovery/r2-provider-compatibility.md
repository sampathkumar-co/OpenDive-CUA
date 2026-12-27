# R2 provider compatibility regression — 2026-12-17

Paired source change diagnosis. Do not erase original failure evidence.

Baseline deed54e96a42deb3e687c2e0eec21bc554a320b5, Windows G2 run 49985999257 job 154078100054: native control discovery contains both edit controls (103 and 104), production UIA campaign 150/150 verified, native dispatch p95 4095 us.

Candidate a4bfebd4d6c94139e6dda92dcd70b114f2bd7f76 changed the COM class from CUIAutomation to CUIAutomation8 and configured IUIAutomation2 timeouts (connection 1000 ms, transaction 1500 ms). Windows G2 run 49986806636 job 154080715143 failed: the initial observation lacked multiline edit 104; 4/150 planned trials attempted and verified; native dispatch p95 3620 us on only four samples. Not a speed improvement claim.

Two descendant revisions reproduced the same missing target and fail-stop:
- c4d71aa97d57499f8ed87ccead39fce4e94f7539, run 49986887844 job 154080968906, 4/150.
- 5f7128af3e82280db6a33bbe29992578bdb570d4, run 49987144398 job 154081800722, 4/150.

The repeated failure and the single-file provider change strongly implicate the provider initialization change. Exact OS/provider internals are not proven. This commit restores the known working COM class and retains the existing supervised action deadline, newly recovered path-pinned appearance verifier, independent witness fixture and readiness changes. No test, selector matching rule, control identity, approval, privacy rule or denominator changed. The UIA8 timeout experiment is retained in Git history, not silently discarded. Reintroduce per-call limits only with separate cross-provider compatibility evaluation and unchanged independent oracles. No fallback or repeated mutation on uncertain outcome.

Shop desktop DESKTOP-5VH8FND reported online. Read-only hardware/toolchain readiness command was refused because the remote security check timed out (PowerShell did not answer in 15 seconds); nothing executed. No shop data accessed or modified.

Pending: current revision CI and actual 150-case run, independent physical qualification, investigate provider-level behavior and separate timeout mechanism if needed. Original gate contract unchanged. No certification.
