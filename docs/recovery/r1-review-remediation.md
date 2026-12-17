# Recovery R1: external review remediation — 2026-12-17

Branch: recovery/opendive-v1. Baseline: eee0e3fcad1d6530b1acb61c3c2e85a3ea276cbb. No gate thresholds changed.

| Finding | Implementation | Revision |
| --- | --- | --- |
| Cloud action schema | Exact examples, strict supported-action allowlist and fail-closed abstention | 93d31b1 |
| Bidi filenames | Reject deceptive formatting controls; retain normal Unicode and script joiners | 335232b |
| Missing file | False only for recognized missing-path errors; other errors remain failures | eba8053 |
| Size inconsistency | Shared 64 KiB file bound, no change to plan/worker IPC caps | eba8053 |
| Cache corruption | Discard invalid ordinary entries; publish complete file using no-clobber temp file persistence | c9d2b60 |
| Cache eviction | Refresh recency on successful recall | c9d2b60 |
| Directory names | Exact Unicode decoding; count unsupported names; validate whole relative path | 0f421e6 |
| Long approval | Summary with size/digest; require full review and separate approval for long creates | 258e2a7 |

Observed all seven hosted workflows successful on c9d2b605bce34034ffeb60ae1c20f13e8d8bdbd3: gate checker 49984040585, Rust 49984040497, Linux G1 49984040473, Windows G1 49984040494, Linux G2 49984040485, Windows G2 49984040474, G3 49984040547. Later revisions require fresh validation. This is workflow status, not independent certification or proof that all original acceptance targets were met.

## Exact dry-run execution

The CLI now emits plan_sha256 alongside the original plan, source and execute fields. For a cloud preview, explicitly consent to planning, save the returned plan object as JSON using a trusted local client, and retain its plan_sha256 independently. Execute with --plan FILE --expect-plan-sha256 HEX --execute --trusted-workspace (or a permitted isolated configuration for supported filesystem actions). Do not send the intent again or enable cloud/cache during digest-bound execution. Whitespace does not affect the typed-plan digest; a different action sequence fails before approval or execution. Exact digest matching does not replace per-action consent and is not a signature, scope binding, or guarantee that future application state is unchanged.

Directory list observations add unsupported (count of names that cannot be represented in the action path grammar). Names alone do not establish file type, permissions or stable object identity. Compatibility library list returns an error if any names would be omitted. Create payloads over 200 characters now require two explicit confirmations: review, then exact action approval. Machine-readable stdout retains the full plan; handle it as sensitive data and update any scripted approvals for long creates.

## Pending
- Review raw G0/G1 artifacts and independent security review; audit worker, process, filesystem, network and cancellation trust boundaries.
- Confirm every test at the current revision, including Windows edge cases, and reproduce provider/model behavior with explicit authorization.
- Inspect cache directory ownership, single-writer assumptions and crash recovery, including disk allocation; do not claim hostile-cache isolation.
- Reconcile G2/G3/G4/G5/G6/G7 branch work without losing safeguards or test evidence.
- Physical laptop required only for real interactive Windows, display/capture, physical voice and hardware resource measurements; not required for current source work.
