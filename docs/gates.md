# OpenDive engineering gates v1

All thresholds are proposed engineering requirements, not current measurements. Gate order is dependency-based: independent work may proceed in parallel but cannot be certified ahead of dependencies. Every metric must be measured against the same source revision, or the evidence is invalid. Never count mock or Python reference results as native Rust/runtime results.

| Gate | Implementation requirement | Evidence required |
|---|---|---|
| G0 | Stable Rust release builds, locked dependencies, Windows and Linux all-feature/offline tests. | Raw CI logs and build manifest (toolchain, OS, source SHA, dependency lock hash). |
| G1 | Capability scoped policy, consent, OS-enforced workspace isolation, bounded deadlines, cancellation and fail-stop. | 200+ adversarial scenarios incl. links/reparse points, concurrent path substitution, prompt injection, malformed actions, secret handling, denied consent, cancellation; independent review. |
| G2 | Persistent Rust COM UI Automation worker, window-scoped selectors, stale-state checks, verified invoke/value actions, app launch readiness. | Real interactive Windows session; 30 unique tasks x 5; raw dispatch traces. |
| G3 | Dedicated browser profile, DOM/DevTools or WebDriver bridge, origin policy, verified navigation/form actions, scoped read-only APIs. | 30 unique tasks x 5; local fixture and origin attack logs; no real purchases/messages. |
| G4 | Windows Graphics Capture, bounded frame buffer, tile change detection, accessibility fusion, visual model fallback. | 1080p capture and grounding trace; hold out at least 200 screenshots, include DPI/multi-monitor and transient changes. |
| G5 | Streaming STT/TTS, voice activity detection, push-to-talk or explicit mic consent, barge-in, cancellation at action boundaries. | 100 trials, varied speakers/noise, hardware timestamps and interruption traces. |
| G6 | Typed parameterized skills, provenance, verified replay, quota enforcement including DB journal/indexes, eviction, no raw recordings. | 100 training workflows, 100 unseen variants, 10k insertions; compare cold and warm with equal outcomes. |
| G7 | Bounded plan-observe-act loop, semantic-first routing, visual fallback, independent outcome verifier, bounded retries and safe recovery. | 100 unseen tasks plus 100 injected failures, no discarded failures. |
| G8 | Professional Windows desktop UI, signed installer, consent controls, logs, visible state/stop, uninstall and upgrade. | 8h soak, idle RAM/CPU measurements on stated hardware, installer and privacy review. |
| G9 | Frozen paired comparison on common tasks with actual Skydive access. | At least 100 matched tasks, 3 repetitions per task/system; include failures and compute paired bootstrap CIs. |

## Measurement definitions
- Dispatch latency: time from authorized action submission to adapter dispatch acknowledgement, not task completion.
- Cancellation: signal receipt to no additional dispatch; separately measure any unavoidable in-flight effect.
- Verified success: independent outcome predicate, not model assertion or process spawn alone.
- Accuracy/success denominator includes every trial, including timeouts.
- Resource metrics: Windows target laptop profile, idle after warmup, 60-second sample, entire process tree; disclose model provider and external services. Disk budget means actual allocated cache bytes including metadata and temporary files, measured under load.
- G9 latency ratio: paired median full-task wall-clock OpenDive/Skydive, bootstrap 95% upper bound; assign a pre-frozen timeout to failed runs. Success delta: paired difference in verified success percentage points, bootstrap 95% lower bound. Require both improvements/non-inferiority; no comparison to microbenchmark nanoseconds. Compare same tasks, initial states, permissions, hardware/network where possible; separately report model effects and any unavoidable differences.
- A release-wide win claim is restricted to the tested population. No blanket claim of beating every Skydive capability.

## Evidence checking
`python -m unittest discover -s tests -p "test_gatecheck.py" -v`

Create an evidence JSON with version=1, revision=full Git SHA, contract_sha256=SHA-256 of compact sorted-key JSON of gates/contract-v1.json, and gates mapping gate IDs to metrics and artifacts. Each artifact has kind, path relative to evidence root, sha256. Run:

`python tools/gatecheck.py --contract gates/contract-v1.json --evidence evidence.json --revision FULL_SHA --root .`

Missing evidence or dependencies block; mismatches fail. The checker validates declared metrics, dependency consistency and file hashes. It does not derive metrics from logs or independently authenticate evidence; reviewers must inspect raw logs and measurement methodology. Do not hand-enter fabricated results.

## Status as of 2026-12-15
G0 through G9 are unpassed. G0 blocked by unavailable local Rust compiler and no observed successful CI. The gate checker itself passed 12 local Python tests; this is not a runtime qualification. Earlier reference cache benchmark is not Rust evidence. G1–G9 contain requirements, not completed implementations.
