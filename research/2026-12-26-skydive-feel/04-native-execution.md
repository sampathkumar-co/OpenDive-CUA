# Fast observe and act on Windows and in a browser

Checked 2026-12-26. **No Windows number here is ours.** `[S]` = page blocked, seen only as a search summary. ESTIMATE = my judgement; test it.

**Answer:** replace the per-call PowerShell with one long-lived Rust process: a UI Automation (UIA) worker, a capture worker and a Chrome DevTools (CDP) connection. Finish each action on an event, not a sleep.

## Latency numbers

| Item | Value | Label |
|---|---|---|
| `powershell -c exit`, 5.1 | 271 ms, best of 60 | MEASURED by [FreSH](https://raw.githubusercontent.com/S42yt/FreSH/master/docs/benchmarks.md), Ryzen 3 7330U, Win 11. Excludes loading UIA; no figure found for that |
| UIA walk of Chrome, 18 interactive elements | 314 ms | MEASURED by a [Windows-MCP user](https://github.com/CursorTouch/Windows-MCP/issues/660), Chrome 158 |
| UIA cached subtree, large Firefox page | about 8 s | MEASURED by an NVDA developer, old Firefox, since fixed [[S]](https://bugzilla.mozilla.org/show_bug.cgi?id=1419992) |
| Desktop Duplication, 1080p | 239 of 240 fps | MEASURED by [DXcam](https://github.com/ra1nty/DXcam), 5900X + RTX 3090. Throughput, not latency |
| Desktop Duplication, one frame | about 7 ms | MEASURED by a blog author, hardware unknown [[S]](https://juejin.cn/post/7716499441234001974) |
| UIA cached snapshot of a small native window, warm | 10-100 ms | ESTIMATE |
| `SendInput` call | under 1 ms | ESTIMATE |

**CDP, MEASURED by me:** Linux container, 4-core 2.1 GHz Xeon, no GPU, Chrome 159, raw WebSocket from Node 22, 1,000-link local page. Range over three runs (one headless, two under Xvfb).

| Operation | p50 | p95 |
|---|---|---|
| `Runtime.evaluate` | 0.26-0.29 ms | 0.52-0.90 ms |
| Click (press + release) | 1.0 ms | 1.6-1.8 ms |
| `mouseMoved` | 16.6 ms (one frame) | 17-17.6 ms |
| Click, then two animation frames | 33 ms | 34 ms |
| `DOMSnapshot` | 15-16 ms | 16-17 ms |
| Full accessibility tree, 5,008 nodes | 103-114 ms | 110-129 ms |
| JPEG screenshot | 51-67 ms | 68-72 ms |

Real sites and Windows will differ.

## (a) UIA worker
- Use a dedicated windowless MTA thread; add and remove event handlers from one thread only ([Microsoft](https://github.com/MicrosoftDocs/win32/blob/docs/desktop-src/WinAuto/uiauto-threading.md)).
- Each uncached property is a cross-process call; a cache request fetches all wanted properties in one call. `AutomationElementMode_None` elements cannot be acted on, so keep full references for targets ([Microsoft](https://github.com/MicrosoftDocs/win32/blob/docs/desktop-src/WinAuto/uiauto-cachingforclients.md)).
- Subscribe rather than poll ([Microsoft](https://github.com/MicrosoftDocs/win32/blob/docs/desktop-src/WinAuto/uiauto-eventsforclients.md)). The default connection timeout is [2 s](https://github.com/MicrosoftDocs/sdk-api/blob/docs/sdk-api-src/content/uiautomationclient/nf-uiautomationclient-iuiautomation2-put_connectiontimeout.md): too long for an interactive loop.
- **Chromium trap:** one UIA walk switched on web accessibility for the whole browser. Nodes rose from 724 to 6,729, and CPU stayed at 7-9% after the client exited ([report](https://github.com/CursorTouch/Windows-MCP/issues/660)). Read only the top-level window through UIA; use CDP for pages.

## (c) Capture
- **Windows Graphics Capture (WGC):** captures single windows; [Magpie](https://github.com/Blinue/Magpie/wiki/Comparison-of-capture-methods) recommends it for compatibility. Removing the border needs user consent and a package-manifest capability ([Microsoft](https://github.com/MicrosoftDocs/winrt-api/blob/docs/windows.graphics.capture/graphicscapturesession_isborderrequired.md)). Keep the border: it is a useful "being watched" signal.
- **Desktop Duplication:** whole monitor, with [dirty and move rectangles](https://github.com/MicrosoftDocs/sdk-api/blob/docs/sdk-api-src/content/dxgi1_2/nf-dxgi1_2-idxgioutputduplication-getframedirtyrects.md). It returns only on a [screen or pointer change](https://github.com/MicrosoftDocs/sdk-api/blob/docs/sdk-api-src/content/dxgi1_2/nf-dxgi1_2-idxgioutputduplication-acquirenextframe.md), and by default [four processes](https://github.com/MicrosoftDocs/sdk-api/blob/docs/sdk-api-src/content/dxgi1_2/nf-dxgi1_2-idxgioutput1-duplicateoutput.md) per session can use it.
- I found no measured head-to-head latency. WGC dirty regions need a runtime support check, which [`windows-capture`](https://crates.io/crates/windows-capture) provides.

## (d) Input
- Prefer UIA patterns (Invoke, Value): they need no pointer movement. Invoke *should* return at once, but [that depends on the app](https://github.com/MicrosoftDocs/sdk-api/blob/docs/sdk-api-src/content/uiautomationclient/nf-uiautomationclient-iuiautomationinvokepattern-invoke.md), so it needs a deadline.
- `SendInput` into a higher-integrity app fails, and [neither the return value nor GetLastError says why](https://github.com/MicrosoftDocs/sdk-api/blob/docs/sdk-api-src/content/winuser/nf-winuser-sendinput.md). Check integrity first.
- Windows [restricts foreground changes](https://github.com/MicrosoftDocs/sdk-api/blob/docs/sdk-api-src/content/winuser/nf-winuser-setforegroundwindow.md); recheck the foreground window just before typing.
- Elevated windows need a [signed UIAccess app in a secure folder, launched by an administrator](https://github.com/MicrosoftDocs/win32/blob/docs/desktop-src/WinAuto/uiauto-securityoverview.md). Declare them unsupported in v1.

## (e) Settling without sleeps
1. Arm the waiter **before** dispatch.
2. Finish on the expected result: value changed, window opened, element gone.
3. Re-read the state: UIA events can fire [when nothing changed](https://github.com/MicrosoftDocs/win32/blob/docs/desktop-src/WinAuto/uiauto-eventsoverview.md).
4. With no predicate, wait for 2-3 quiet frames in the target region (33-50 ms, ESTIMATE), ignoring carets and animation.
5. Browser: DOM predicate plus two animation frames; for navigation, [CDP lifecycle events](https://github.com/ChromeDevTools/devtools-protocol/blob/master/json/browser_protocol.json).
6. Always set a deadline; report "not settled", never success.

Microsoft's [Hybrid Computer Use](https://github.com/microsoft/Hybrid-Computer-Use) similarly batches steps and waits in one call and returns an accessibility diff.

## (f) Browser protocol
Use CDP for Chromium. BiDi mode in Puppeteer was 64% slower than CDP at the median ([project CI data](https://github.com/GoogleChromeLabs/chromium-bidi/blob/gh-pages/bench/data.js), 2026-09-17, Ubuntu); keep BiDi for Firefox. Chrome 136+ ignores the debugging port on the [default profile](https://github.com/trycua/cua/issues/2916), which fits G3's dedicated profile. Avoid needless `mouseMoved` calls: each costs a frame.

## (g) Crates (crates.io, 2026-12-26)

| Crate | Version, date | Licence |
|---|---|---|
| [windows](https://crates.io/crates/windows) | 0.101.0, 2026-11-30 | MIT/Apache-2.0 |
| [uiautomation](https://crates.io/crates/uiautomation) | 0.26.0, 2026-12-12 | Apache-2.0 |
| [windows-capture](https://crates.io/crates/windows-capture) | 2.0.1, 2026-08-08 | MIT |
| [xcap](https://crates.io/crates/xcap) | 0.11.0, 2026-12-22 | Apache-2.0 |
| [enigo](https://crates.io/crates/enigo) | 0.6.1, 2025-08-28 | MIT |
| [chromiumoxide](https://crates.io/crates/chromiumoxide) | 0.9.1, 2026-02-25 | MIT/Apache-2.0 |
| [thirtyfour](https://crates.io/crates/thirtyfour) (WebDriver) | 0.38.3, 2026-11-14 | MIT/Apache-2.0 |

From their source: `uiautomation` has MTA setup, caching and events, but no timeout or event-coalescing calls; use `windows` for those. It needs `windows` 0.101 while `windows-capture` needs 0.62, so both versions get compiled and their types do not mix.

## (h) Other systems (crates only, not evaluated)
- **macOS:** [axuielement](https://crates.io/crates/axuielement) 0.11.0, [screencapturekit](https://crates.io/crates/screencapturekit) 12.0.2.
- **Linux:** [atspi](https://crates.io/crates/atspi) 0.30.0, [ashpd](https://crates.io/crates/ashpd) 0.14.3 (portals), [reis](https://crates.io/crates/reis) 0.7.1 (libei input).

## Are the gate thresholds realistic?
- **G2, dispatch p95 ≤ 10 ms:** realistic for the worker and `SendInput`; at risk if the clock includes a slow app's Invoke. Time the two separately.
- **G3, dispatch p95 ≤ 25 ms:** realistic. A move plus click is about 18 ms by my Linux numbers.
- **G4, 60 fps at 1080p:** realistic, but needs a test source that changes 60 times a second.
- **G4, changed region p95 ≤ 16.67 ms:** plausible from frame arrival; unlikely from the app's change on a 60 Hz screen, where composition can use a whole frame. Define the start point.
- **G4, perception p95 ≤ 250 ms:** unproven; plausible for UIA or a small local model.
- **Missing:** none of these measures feel. Add action-to-settled and observation p95.

## Recommended build order
1. Persistent UIA worker with cached, window-scoped snapshots and per-stage timing: `uiautomation`, plus `windows` for timeouts.
2. Verified Invoke and Value actions with event-based settling: `uiautomation` (`event` feature).
3. Browser worker on a dedicated profile: `chromiumoxide`.
4. Guarded `SendInput` fallback with integrity and foreground checks: `windows`.
5. Capture with dirty regions, for settling and visual fallback: `windows-capture`.
6. Run the whole set on a real Windows laptop, then freeze the gates: `windows` (QueryPerformanceCounter).
