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

## Increment 4: supervised workers and platform boundaries (unqualified)
- CLI broker authorizes every action and sends a bounded typed request to a new process. Worker revalidates schema, policy and root identity; Linux isolated worker closes inherited descriptors, installs Landlock and seccomp before dispatch. Broker itself is trusted and not confined. Direct library Engine::run remains synchronous and is not a cancellation-qualified public embedding interface.
- 15-second action and 35-second model-worker deadlines; 10 ms poll and 100 ms bounded reap grace. On cancel or timeout, terminate worker and stop the plan. Output is capped at 1 MiB and input at 512 KiB. A completed or in-flight syscall may have already modified state; report uncertain outcome, never auto-retry or claim rollback. Uninterruptible kernel operations and broker startup/approval IPC are separate boundaries.
- Linux seccomp denies socket families, execution, io_uring and selected process/mount operations in addition to Landlock. This denylist is not an arbitrary-code sandbox. Nested mutating paths are disabled in isolated mode pending hostile-parent-race qualification. Read paths continue using openat2. A deterministic kernel test moves a held parent outside the root and attempts mkdirat. Root authority is inode-bound; a hostile same-UID external actor can move an already-created file or the authorized root, so this is not a complete adversarial guarantee.
- Windows uses a kill-on-close Job Object before sending any work, read/no-delete sharing handles for workspace root and nested directory components, no-follow file opens, hardlink/reparse checks, exclusive creation and same-handle readback. Filesystem workers impersonate a reduced token (disabled privileges and deny-only administrators). No user ACL changes. This is NOT full Windows filesystem/network confinement. Windows --isolated still refuses; AppContainer with a provisioned capability-scoped workspace and independent tests remains outstanding. Trusted ancestors above the workspace and filesystem semantics are assumptions.
- New fixture tests measure cancellation of supervised sleeping processes (not an active filesystem syscall) and check deadlines, root identity mismatch, nested writes, moved-parent confinement, UDP/Unix socket rejection, Windows root rename/hardlink/junction behavior and Windows isolated-mode refusal.
- G0 qualified at b0fa186ff69a15acceae30b35f7d2ccbc6d76283; this new branch requires fresh qualification. Original gate thresholds unchanged. G1 is not certified.

## Increment 5: Linux-first qualification work
- Linux action worker applies read-only Landlock rights for read/list/exists and the existing create-capable rights only for approved mutations. The direct read-only kernel test verifies denied writes, creation, deletion and rename.
- Linux supervisor creates a process group, sets parent-death SIGKILL before exec, and terminates the group on cancellation. The separate test fixture uses a real blocking FIFO read with a readiness handshake, verifies process reaping, and records 30 latency samples. It does not expose FIFO actions in the product or claim every possible kernel wait is interruptible.
- The release CLI adversarial campaign covers 34 scenario classes with 10 distinct fixture instances each (340 negative trials planned), plus 30 positive control actions. It records each response, stage, actual root/outside fixture snapshots, canary leakage and false success. It is a bounded generated campaign, not proof of zero side effects outside the monitored fixtures.
- Linux CI runs this campaign separately from cross-platform qualification. Windows failure remains visible; no Windows test is skipped and no acceptance contract is changed. Linux-scoped evidence cannot qualify the original cross-platform G1 gate or substitute for independent review.

## Increment 6: Windows handle-relative filesystem boundary
Root pin now requests FILE_READ_DATA/FILE_LIST_DIRECTORY as well as attributes; metadata-only access did not enforce the intended sharing reservation. All Windows descendant operations open one validated component relative to a pinned parent via NtCreateFile, no-follow, no delete/write sharing, with object type/reparse/hardlink checks. Directory enumeration uses the native directory handle, not a path. Exclusive create and same-handle readback remain. Regression coverage for prior DELETE access, root rename, relocated ancestor substitution, repeated directory enumeration and exclusive creation. A pinned root is an object capability; moving a trusted ancestor cannot redirect it to a different object. This does not add Windows AppContainer isolation, network confinement, or independent review; Windows isolated mode remains fail-closed. Contract unchanged.

## Increment 7: process-tree network syscall audit
The 340 negative and 30 positive Linux CLI trials now execute under strace -f -e trace=%network. Raw per-trial traces are kept alongside filesystem snapshots and event logs. Missing trace, timeout or any network-related trace line fails the campaign; no silent fallback. This conservatively includes attempted/denied network calls and local socket operations. A separate kernel test still verifies active socket denial against a listening loopback endpoint. This is scoped to these isolated CLI trials; it is not a claim of arbitrary-process or Windows network confinement. Timing under tracing is not used as an uninstrumented cancellation metric.
