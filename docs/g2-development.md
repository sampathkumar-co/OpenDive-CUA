# G2 development increment 1 (not qualified)

Base: 31030925064cfc5433805ae6195867ac58c7d00a, Linux G1 campaign passed on that revision; Windows G1 and independent review remain open. The G2 dependency on G1 is unchanged.

Implemented:
- Native Win32 read-only enumeration of visible top-level windows (no PowerShell subprocess).
- Bounded snapshots, PID, handle, class and title. Rechecks process/thread identity during discovery, rejects incomplete snapshots for selection.
- Cross-platform exact selector/revalidation logic and eight regression tests. No fuzzy or coordinate fallback. No mutation added.

Limitations: EnumWindows is not UI Automation COM. No persistent native worker, control-level UIA selectors, click/type/value or verified launch. HWND reuse and application state changes require stronger dispatch-time checks before actions. No desktop inspection on Linux yet; Linux AT-SPI can be developed as a separate backend. The current G1 supervisor deadline remains active for the one-shot CLI worker. CI on a noninteractive desktop does not establish interactive task success.

Unchanged G2 contract: 30 distinct Windows tasks, 150 trials, >=95% independently verified success, p95 native dispatch <=10 ms, zero unsafe stale-selector actions, persistent native worker, zero false success. G1 must pass before G2 can qualify.

Next: persistent COM worker and UI Automation control snapshots; deterministic fixture applications with independently observable postconditions; explicit per-action consent; verified control invocation and value changes; Linux AT-SPI adapter; interactive Windows tests at home. Do not enable launch or mutation simply to pass smoke tests.

## Increment 2: native Linux read-only semantic observation
Native libatspi loaded on demand through its C ABI, using the existing libc dependency. A supervised action observes a user-approved application PID for 1–4 snapshots, reusing one accessibility session. No arbitrary D-Bus method execution or mutation. A separate inventory action lists application PIDs. Tree budgets: 64 nodes, depth 8, bounded labels, no text/value interfaces or password labels. Object paths are observation-local ordinal paths, not globally stable identities. A new shared model rejects incomplete frames, duplicates, stale labels, wrong PID and non-fresh sequence. The worker remains persistent only for the approved bounded observation series; cross-action persistence and Windows COM remain unimplemented.

Real GTK fixture CI under Xvfb and a private D-Bus session checks explicit denial, three observed frames, actual button role/name and absence of a password canary. Native observation timings are not G2 dispatch latency. No Windows security fixes or gate contract changes. No user laptop used.

References: https://gnome.pages.gitlab.gnome.org/at-spi2-core/libatspi/ ; https://gnome.pages.gitlab.gnome.org/at-spi2-core/devel-docs/doc-org.a11y.atspi.Accessible.html

## Increment 3: real fixture invocation
The first GTK CI run reached the actual AT-SPI tree but failed the button label assertion: the installed library reports the role as 'button' rather than 'push button'. Accept both canonical spellings for read-only labels. Added a separate explicitly ignored-by-default native invocation experiment, run explicitly by dedicated Linux G2 CI under Xvfb and a private D-Bus session. It spawns its own GTK fixture, pins the fixture PID, resolves an exact role/path/label twice, requires a single named Action interface, rejects stale labels, invokes once, verifies the changed accessible label, and independently checks the fixture's printed click counter. Twenty trials on one button are not thirty distinct tasks or a G2 pass. Raw dispatch and verified completion timings are separate. The general CLI remains read-only, and no Windows G1 failure or gate contract is modified.

## Increment 4: native multi-control experiment
A dedicated GTK fixture and read-only state oracle support 150 planned trials across five operation classes: button counter, checkbox on, single-line text replacement, multiline text replacement, checkbox off. Text operations resolve exact fixture-local identity, reject passwords and stale identities, use EditableText and Text readback, and verify full independent fixture state after every action. Fixture launch readiness is verified by PID and frame title. One accessibility session persists across the sequence. Test-only code does not enable arbitrary desktop mutations or provide a production cross-action worker. Five operation classes are not thirty distinct desktop tasks. No Windows result or gate qualification is implied. Preserve every raw trial and report failures rather than excluding them.

## Increment 5: supervised production read-only persistent Linux desktop worker
The CLI lazily creates a dedicated process after the first approved desktop action, reuses one AT-SPI session across separately approved observations, and kills it on denial, cancellation, timeout, malformed frames, or plan completion. Bounded line-framed typed IPC, 15-second per-action deadlines, 32-step session cap, PID/sequence checks, no automatic replay. The endpoint only accepts DesktopInspect and DesktopObserve; isolated mode still denies desktop. General desktop mutation remains test-only. Worker is a same-UID process, not an arbitrary-code sandbox. The GTK CI now observes the same application through two approved actions in the same worker and explicitly denies a later action in a separate run. Windows native interactive worker and qualification are still pending.

## Increment 6: native Windows UIA COM fixture
Added a native C++ Windows SDK experiment with a persistent IUIAutomation COM session, separately spawned disposable Win32 GUI, process-pinned element resolution and revalidation, Invoke/Toggle/Value patterns and independent Win32 state oracle. Planned 150 interactions across five classes; each success is logged, failures stop and remain visible. No shell automation or coordinate injection. This is a fixture-only helper, not the production Rust desktop adapter; Win32 HWND identity is scoped to the spawned test application. Hosted Windows may lack a suitable interactive desktop or multiline ValuePattern support. The new CI attempts compilation and real interaction; no assumption of success. G1 Windows isolation and 30 distinct tasks remain pending. No physical laptop or gate changes.

## Increment 7: preserve and address failed CI
Windows COM fixture failed compilation because SetValue expects BSTR; now uses an owned SysAllocStringLen/SysFreeString pair. Linux multi-control fixture failed during round 0 check_off before dispatch on a negative AT-SPI child count. Added at most two short retries for this read-only negative count, with diagnostic logging, not for mutations or uncertain results. The failed workflow remains part of evidence. Re-run all regressions and record failures if they persist.
