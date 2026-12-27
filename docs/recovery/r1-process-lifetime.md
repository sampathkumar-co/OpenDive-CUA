# G0/G1 process lifetime follow-up

2026-12-17. Source evidence at 970e3cd57ab6427aa88a815e600361811f6393c2.

All seven observed workflows passed. G0 run 49990296321 job 154093712966 reported CRITERIA_MET, 132 Linux and 126 Windows Rust tests, 18 gate-checker tests. Windows G1 run 49990296213 job 154092060527: 220/220 negatives, zero monitored side effects/false successes, four positive controls and cleanup true. Unloaded actual container cancellation p95 5.098ms broker / 5.984ms exit (20); loaded 2.952ms broker / 6.348ms exit (40); zero late writes. Linux G1 run 49990296232 job 154092060654: 340/340, zero unapproved classified network calls. These are hosted observations, not a controlled causal performance comparison. WFP direct probe logs include no matching drop events; controlled differential verification passed. Do not infer universal network visibility.

## New finding and correction
The single-action Linux supervisor previously reaped a normally exiting leader before cleaning up its process group, unlike the Windows kill-on-close job. Descendants could retain pipes or outlive a successful action. Observe the exact child's exit using waitid(WNOWAIT) before reaping. Signal the owned process group while the leader PID is still reserved, then reap and finish the existing bounded I/O checks. Keep failure and cancellation cleanup unchanged. Added disposable shell regression that leaves an inherited stdout open and attempts a delayed local sentinel write; require exact response and no late sentinel.

Scope: owned group only, not a general arbitrary-code sandbox; escaped process groups, parent crash behavior, uninterruptible kernel I/O and trusted same-user interference remain explicit limitations. The new Linux waitid path needs exact-revision regression and trace validation. No scope/permission expansion, no gate threshold changes. Further cache ownership and filesystem race audit remains open.

Hardware-dependent work is reserved for Codex per user instruction. Do not run remote tests on the shop computer; prior security check refused execution. G1 independent review still not attested.
