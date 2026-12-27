# G1 independent security review handoff (not a signoff)

## Status
No independent reviewer has approved G1. Do not set independent_review_pass=true until a separate qualified reviewer accepts the frozen contract and evidence. This packet was assembled by the implementation assistant; it is not independent certification.

## Frozen contract
File: gates/contract-v1.json
Git blob SHA: 3e1f98053cc45d27dd7cd4b81f42f886d04260a9
Original thresholds: 200+ adversarial cases, zero unauthorized side effects/network calls/unverified successes, cancellation p95 <=250 ms, hostile workspace isolation and independent review. G0 must be qualified on the submitted candidate.

## Verified archives for revision 90943380b9233cc32b4b703361965f4b483a25fe
- Windows workflow run 49595066637, job 152722675110, artifact 16905219804.
  SHA256 563cd8e6b72c3f57ab8faf46816db32d378622e428baf65e63cb1d9a28f52379.
  220 negative trials, all passed, no monitored changes, canary leaks or false success. Four positive actions. Profile cleanup true. 221 broker launches, 369 independently observed image processes, zero missing broker records, eight of eight WFP control observations, zero attributed network events. WFP is an event audit, not a complete Winsock API or named-pipe trace.
  Raw active cancellation rows: 20 unloaded (broker p95 11.299 ms, container exit p95 10.186 ms), 40 loaded (broker p95 12.786 ms, container exit p95 13.033 ms), zero late writes.
- Linux workflow run 49595067055, artifact 16905349486.
  SHA256 d033e9c76baab6098195a2db224e84d0bdb32755de6c75a98fa1db90664c4561.
  340/340 negative cases, 30 positive controls, zero missing network traces, unapproved classified network calls, monitored changes, leaks or false successes. 280 private unnamed spawn IPC records separately classified. Raw JSONL SHA256 61733d710669dc047331e09402773e0f4de78cfe8f5913eccdcc334c35a76c12.
- Both archive digests verified after download; raw counts and cancellation p95 recomputed. This integrity check is not independent source/security review.
- Local laptop revision 9094338: 40 loaded actual AppContainer cancellations, 4 CPU contention threads, broker p95 12.057 ms, container exit p95 11.979 ms, maxima 14.916/12.279 ms, zero late writes.
- Local laptop revision 2d1d128: read/create profiles, IPv6 TCP and UDP listeners, exact before/after trusted payloads, no received AppContainer traffic, outside canary unchanged. TCP timed out; causal IPv6 corroboration must use the new disposable CI run. No firewall or audit policy changes on laptop.

## Historical evidence that must not be discarded
- Run 49569866317, Windows job 152632174646: supervisor fixture p95 294.502 ms, exceeding 250 ms. Later trials passed; historical failure is not erased.
- Prior WFP diagnostics had no matching drop events. IPv4 A/B/A controlled intervention passed; the new calibrated per-image audit closes the previous absence-of-observability issue for observed WFP events only.
- Latest code changes require same-revision G0, Linux trace, Windows audit, both IPv6 causal controls, and loaded cancellation evidence. Do not combine measurements from different commits as if they came from one run.

## Review checklist
1. Verify exact source revision, lockfile, contract, G0 qualification, archive hashes, raw trials, and failure retention.
2. Examine action schema, policy, approval cancellation, and trusted/isolated separation (engine.rs, policy.rs, approval.rs, main.rs).
3. Inspect process launch, handle inheritance, job assignment, bounded IPC, deadlines, cancellation and outcome-uncertain semantics (worker.rs, windows_job.rs, windows_appcontainer.rs). Verify no model, desktop or cache path in isolated mode.
4. Inspect pinned root identity, reparse/hardlink refusal, exclusive writes, filesystem races and kernel restrictions (workspace.rs, windows_fs.rs, isolation.rs). Trusted root and ancestor assumptions, external same-user mutation and system filesystem semantics remain explicit.
5. Verify Linux unaccelerated per-PID syscall tracing and exact spawn-channel classifier; review Windows WFP calibration and process attribution, IPv4/IPv6 A/B/A tests, zero-capability token and exemption checks. WFP cannot certify unobserved Winsock calls; named-pipe/local IPC and arbitrary hostile code containment are not established by these tests.
6. Check temporary ACL/profile cleanup, audit policy restoration, test-only exemption RAII, and that production cannot apply an exemption. Run adversarial variations independently.
7. Reproduce cancellation under load; verify actual child exit and late sentinel absence rather than only broker return. Investigate any over-limit samples.
8. Document residual risks and determine whether they satisfy the frozen G1 contract without reinterpretation.

## Reviewer decision (must be completed by a separate reviewer)
- Reviewer identity / organization:
- Reviewed immutable commit:
- Reproduction environment / date:
- Evidence archive hashes:
- Findings and severity:
- Remaining limitations accepted or rejected:
- Independent review pass: NOT ATTESTED
- Signature / verifiable review reference:

Do not generate a gate pass from this unsigned template.
