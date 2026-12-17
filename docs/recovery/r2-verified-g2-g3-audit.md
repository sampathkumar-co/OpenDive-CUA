# R2 corrected G2 evidence and G3 boundary audit

2026-12-17. Verified raw Windows G2 job logs at recovery revision 465e777998c4792ca2e67d8e2a69fdedb718649e.

All seven observed workflows passed: Linux G1 49988041488, Windows G1 49988041663, Linux G2 49988041525, Windows G2 49988041697, G3 49988041581, Rust 49988041539, gate checker 49988041503.

Windows UIA job 154084731981: 150 planned, attempted and independently verified native fixture operations; dispatch p95 6114 us. Stale state, consent denial, stale process, swapped native handle, stale runtime ID denied; oracle unchanged. The three 4/150 failed UIA8 candidate campaigns remain historical failures. This verifies restoration of fixture compatibility, not independent real-world qualification.

Procedural job 154084731631:
- Native patterns: 5/5 verified; 5 stale denials.
- Appearance verification: 3/3, scoped goals 3/3; development evidence only.
- Capability cache: 20/20, 80 matched pairs, live median 75589 us, cached 69228 us; live p95 138032 us, cached 139434 us. Median improves, p95 does not. Keep opt-in.
- Metadata-first search: 10/10, 20 matched pairs; live median 988334 us versus prefilter 589796.5 us, live p95 1212197 us versus prefilter 785914 us. These are discovery times, not native action dispatch. No claim of end-to-end speed or broad transfer.

## G3 initial source audit
Browser runtime is a separate trusted, limited-origin execution surface, not a general website agent or arbitrary-code sandbox. Existing exact origin scope, disposable contexts, blocked service workers and WebSockets, redirect checks, pinned element handles, bounded framed IPC, worker supervision, human consent, fail-stop and native approval rules retained.

New defense-in-depth: ordinary browser interpreter no longer inherits OPENDIVE_API_KEY; terminal batch approvals use exact JSON with dangerous terminal/bidi controls escaped, as in workspace CLI. Machine-readable session protocol unchanged. This is not general environment isolation; other credentials, interpreter and dependencies remain part of trusted deployment assumptions. Synthetic regression added. New CI required.

Remaining: full G3 network and origin boundary audit (including untrusted same-origin behavior, resource limits, direct proxy and API routes), adversarial browser tests and distinct real tasks; remaining G2 research/holdout reconciliation; independent security review; physical Windows and display/voice tests. No new inference or laptop use. No acceptance threshold changed.
