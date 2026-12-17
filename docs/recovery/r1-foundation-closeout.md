# R1 foundation closeout and regression handoff — 2026-12-17

## Decision

End the current open-ended G0/G1 hardening phase and proceed to G2/G3 recovery and development. Retain the implemented corrections. No frozen requirement is relaxed; G1 is not certified and independent review remains outstanding. Advanced separate-principal deployment is deferred, not represented as implemented. This is a development closeout, not a release authorization.

## Exact source candidate

a0f446320e8e1a244a8b9ae81ff334673ed494dc, compared to the previously green 465e777998c4792ca2e67d8e2a69fdedb718649e. Seven intervening commits, no divergence. Source changes limited to browser credential/prompt boundary, worker lifecycle, workspace/memory integrity, Windows native creation verification, G0 verifier and regression tests. Frozen gates unchanged. Earlier UIA8 failure remains recorded, not removed.

All seven workflows observed successful on the candidate: Rust 49993458680; gate checker 49993458814; Linux G1 49993458691; Windows G1 49993458681; Linux G2 49993458643; Windows G2 49993458672 (all three jobs success); G3 49993458666.

Raw job logs inspected:
- G0 154104540970: CRITERIA_MET, 141 Linux, 127 Windows, 19 gate-checker tests; baseline 130/124/16.
- Linux G1 154102388415: 340/340, zero monitored side effects, false successes, unapproved classified network calls.
- Windows G1 154102388197: 220/220, zero monitored side effects, false successes, four positive controls, cleanup true. Read/write profile differential positive and negative controls successful. 20 unloaded active cancellation trials broker p95 2.857ms / child exit p95 2.449ms; 40 loaded broker p95 4.486ms / child exit p95 4.119ms; zero late writes. Earlier 294.502ms failure remains historical evidence. WFP is not complete network/IPC visibility.
- Windows production UIA 154102388741: 150/150, p95 5.796ms; stale state, consent, process identity, swapped handle, runtime denials passed, oracle unchanged.
- Linux browser 154102388790: all three 150/150 synthetic campaigns, no outside fixture server requests. Cold dispatch p95 34.796ms; two warm batches 25.291 and 24.787ms. Windows 154102388566: test-ID and DOM campaigns each 150/150, p95 26.962 and 26.958ms, zero outside fixture server requests. These are not official real-world qualification.
- Comparison: baseline native dispatch 6.114ms, loaded cancellation 5.113ms, Linux warm test-ID dispatch 28.065/29.039ms, Windows warm test-ID 33.707ms. No apparent regression in selected metrics; independent CI runner variance prevents causal attribution. Worker startup, cache scan overhead, real-world usability and resource usage are not fully benchmarked. Do not infer a universal speedup.

## Intentional compatibility changes

Linux isolated mutations reject group/world writable or differently owned roots; ordinary trusted mode unchanged. Legacy cache keys v2 cause cold misses, exclusive lock rejects concurrent openers; Rust standard library lock requires >=1.89. These are deliberate compatibility costs, not unmeasured claims of zero regressions. No forced chmod/chown, no cache bypass, no automatic replay. Read postconditions may reject concurrent edits. Directory creation cannot prove atomic identity against equivalent-credential external writers. No privilege expansion or general shell authorization.

## Deferred, not waived

- Separate OS principal/private workspace for malicious equivalent-credential external actors; mount namespace alone insufficient. Current isolated workspace/ancestor trust requirements remain.
- Full Windows cache ACL ownership proof, hostile same-user cache replacement, independent archive preservation and recomputation, source review and security attestation.
- Physical timing, cancellation, application coverage and stronger deployment experiments via Codex on explicitly authorized disposable fixtures. No shop billing or customer data.
- G1 contract remains blocked until independent review and all required evidence are satisfied on a nominated exact revision. G0 criteria met for the source candidate above; subsequent documentation/source commits need their own CI evidence.

## Next

Resume G2/G3 generalized recovery; prioritize remaining provider-transfer oracle independence, distinct unseen application tasks, G3 origin/network scope and latency. Do not lower targets or use synthetic tests to qualify real-world tasks. Reopen G1 on any concrete regression or boundary failure, not speculative hardening. Before later product qualification, nominate exact consolidated revision, archive hashes/logs, and obtain independent review. Hardware work via Codex when needed. This document changes no executable code.
