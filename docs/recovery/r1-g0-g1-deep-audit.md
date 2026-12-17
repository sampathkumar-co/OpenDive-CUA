# G0/G1 deeper audit increment — 2026-12-17

Exact evidence revision: 465e777998c4792ca2e67d8e2a69fdedb718649e.

G0 run 49988041539, qualify-g0 job 154086938638: CRITERIA_MET; 130 Linux and 124 Windows successful Rust tests (minimum across all-features/no-model configurations); 16 gate-checker tests. Locked offline commands and manifest qualification completed on both platforms. G0 status applies to that revision only.

Windows G1 run 49988041663, job 154084731387: 220/220 negative cases passed, zero monitored side effects and false successes, four positive controls, profile cleanup true. IPv6 causal denial differential positive and negative controls passed for both read and write profiles. 20 unloaded active AppContainer cancellation trials: broker p95 2.854ms, child exit p95 2.507ms, zero late writes. 40 loaded trials (2 contention threads): broker p95 5.113ms, child exit p95 6.713ms, zero late writes. Linux G1 run 49988041488 job 154084731103 successful; raw log reports zero false successes and unapproved classified network calls. Archive-level verification and independent review remain open.

## New hardening
- The prior Windows ordinary/persistent worker spawn ran before job assignment, relying on the worker waiting for IPC. Use shared CREATE_SUSPENDED spawn, attach kill-on-close job, then resume; existing browser supervisor used the same resume mechanism. Errors drop the unresumed process; no fallback outside containment. This tightens process-start ordering, not arbitrary native-code isolation. Regression checks actual job membership. Benchmark startup/cancellation cost and rerun all prior tests before adoption.
- G0 manifest validation rejects aliased duplicate log paths, absolute/traversal paths, terminal symlinks and numeric/boolean confusion. Regression tests use synthetic evidence exclusively; not counted as real runtime evidence.
- No gate targets changed.

## Open review boundaries
G1 independent review NOT ATTESTED. Raw evidence still needs independent preservation and recomputation. Windows trusted-mode reduced token, profile ACL provisioning, WFP event visibility and Linux Landlock/seccomp denylist are limited trust boundaries, not a general arbitrary-code sandbox. Do not claim zero network effects outside tested and observed scope. Linux worker process group cleanup after successful leader exit and trusted cache directory ownership remain audit items. Physical validation remains pending; shop computer security check previously timed out, not bypassed. No physical device used for this increment.

New revision requires fresh same-revision G0/G1 evidence. Security scan plugin native launcher context not available in this chat; this is manual source/CI review, not an independent scanner report or certification.
