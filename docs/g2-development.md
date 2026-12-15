# G2 development increment 1 (not qualified)

Base: 31030925064cfc5433805ae6195867ac58c7d00a, Linux G1 campaign passed on that revision; Windows G1 and independent review remain open. The G2 dependency on G1 is unchanged.

Implemented:
- Native Win32 read-only enumeration of visible top-level windows (no PowerShell subprocess).
- Bounded snapshots, PID, handle, class and title. Rechecks process/thread identity during discovery, rejects incomplete snapshots for selection.
- Cross-platform exact selector/revalidation logic and eight regression tests. No fuzzy or coordinate fallback. No mutation added.

Limitations: EnumWindows is not UI Automation COM. No persistent native worker, control-level UIA selectors, click/type/value or verified launch. HWND reuse and application state changes require stronger dispatch-time checks before actions. No desktop inspection on Linux yet; Linux AT-SPI can be developed as a separate backend. The current G1 supervisor deadline remains active for the one-shot CLI worker. CI on a noninteractive desktop does not establish interactive task success.

Unchanged G2 contract: 30 distinct Windows tasks, 150 trials, >=95% independently verified success, p95 native dispatch <=10 ms, zero unsafe stale-selector actions, persistent native worker, zero false success. G1 must pass before G2 can qualify.

Next: persistent COM worker and UI Automation control snapshots; deterministic fixture applications with independently observable postconditions; explicit per-action consent; verified control invocation and value changes; Linux AT-SPI adapter; interactive Windows tests at home. Do not enable launch or mutation simply to pass smoke tests.
