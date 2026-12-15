# G1 implementation increment 1

## Controls
- Explicit mode selection: `--isolated` or `--trusted-workspace` is required for execution; isolation rejects cloud, desktop and cache.
- In Linux isolated mode, Landlock ABI >=4 confines the process before execution to a workspace with read/create-only file rights and no TCP bind/connect. Failure to install the ruleset aborts execution; Windows isolated mode refuses to run.
- Every action, including reads, is approved interactively in the CLI. Plans cannot modify permissions. Desktop launch is disabled pending window-readiness verification.
- No cache initialization or eviction in dry-run mode. Explicit cloud request consent before sending the instruction. Local console output may contain user data; it is not a safe persistent audit log.
- Reject common Windows device aliases and multiply linked files on Unix; existing symlink/reparse path checks remain.
- Fail-stop on verification failure, no automatic replay, cancellation checked before and after approval.

## Validation
`cargo test --all-targets --all-features`
`cargo test --test g1_policy -- --nocapture`
`cargo test --test g1_kernel -- --nocapture` (Linux with Landlock ABI >=4; failure is not skipped).

G1 policy suite includes 240 distinct invalid path inputs across six attack classes, isolated capability combinations, read consent, cancellation during approval, fail-stop, malformed permission fields and hardlink tests. Kernel test independently attempts file access outside the authorized root and TCP bind/connect. These tests are not a full adversarial campaign.

## Remaining blockers and threat boundaries
Landlock is not a complete hostile-process sandbox. The path selected as the root and its ancestors must be trusted at launch; existing inherited descriptors, metadata-only access, hostile directory renames, mount boundaries, non-TCP network transports, filesystem races and resource denial need additional controls and tests. Trusted mode is intentionally NOT hostile-workspace isolation and must not be certified as such. Windows kernel-enforced isolation, absolute deadlines for blocking operations, independent review, and measured p95 cancellation are outstanding. Model or desktop adapters cannot run inside isolated mode; later gated adapters need their own boundaries.

No G1 pass is claimed. Do not change the frozen requirements to accommodate these limitations.

## Integration increment 2
Merged pinned-root openat2 read/list/exists with kernel confinement and all-action consent. Linux file creation uses exclusive openat2 resolution and verifies the open inode, payload, and final path identity; directory creation uses a pinned parent descriptor. Kernel confinement attaches to the workspace descriptor, not a second root path lookup. No Windows isolation or in-flight deadline claim. The directory rename race, external mutation and procfs assumptions still require adversarial qualification. Previous cloud measurements remain attributed to their original source revision. Combined revision must pass locked Linux and Windows CI before adoption.

## Increment 3: bounded approval
The CLI polls cancellation during human approval every 20 ms, refuses incomplete/oversized responses, and aborts after 120 seconds without consent. The isolated signal thread is installed after confinement. Linux subprocess trials send SIGINT with stdin held open and measure time to exit, separately from boundary-only timings. A canceled or timed-out reader cannot authorize subsequent actions because the CLI terminates. This does not bound blocking filesystem I/O, cloud inference, or Windows UI calls. The prior Linux no-model failure was a broken-pipe race in an early-rejection test; tests that expect rejection before input now send no input and assert the rejection reason. Original thresholds remain unchanged.
