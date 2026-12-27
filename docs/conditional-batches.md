# Conditional batches on Windows

Build with `--no-default-features --features visual-ocr`. Use a trusted local
browser environment and a disposable user-owned application. Start the broker
from a trusted client with the following arguments.

```powershell
opendive browser --execute --session --trusted-local-browser --trusted-desktop-batch --session-permissions --python ABSOLUTE_PYTHON --origin http://127.0.0.1:8080
```

After the ready event send one JSON line containing a steps array. Respond to
approval requests according to [session permissions](session-permissions.md).
Only a trusted operator may answer. Never forward raw agent text to stdin.
Ctrl+C stops the active batch. Grants end when the process exits. The batch
accepts 2–8 steps including the final unconditional browser finish. There is
no interactive revoke frame inside a running batch.

Example for a disposable site, formatted for reading. Send it on one line.

```json
{
  "steps": [
    {"kind":"browser","action":{"type":"navigate","url":"http://127.0.0.1:8080/","expected_title":"Local test"}},
    {"kind":"browser","action":{"type":"probe_text","id":"dom_id:state","expected":"ready"}},
    {"kind":"browser","when":{"probe":2,"equals":true},"action":{"type":"drag_transition","id":"dom_id:source","destination":"dom_id:dest","verify_id":"dom_id:state","before":"ready","expected":"moved"}},
    {"kind":"browser","action":{"type":"finish"}}
  ]
}
```

- Browser actions use the existing G3 worker. Structured desktop steps use
  `{"kind":"desktop","goal":...}` with a live Goal and current UIA scope.
  A phrase enables native-first G4 disambiguation. Add `"require_visual":true`
  to require an independent local OCR hit before the native operation.
  Only supported goal types can request visual assistance.
- A desktop probe uses a query with capability `read` and desired state
  `{"kind":"probe_text","expected":"draft"}`. Both probe types compare exact
  text. Conditions cite a previous unconditional probe by one-based index.
  They refer to a past observation. They do not guarantee that a different
  application still has that state at dispatch. Never use them as consent.
- Each executed action still receives its own policy checks. Disabled branches
  skip dispatch. An omitted value, ambiguity, denial, cancellation, worker
  failure or verification error stops the batch. No retry or rollback occurs.
  The final event reports executed and skipped steps, not independent task success.
- Drag uses HTML5 events with a fresh DataTransfer, revalidated handles and a
  separate text change witness. No OS file dragging or pointer injection.
  A handler can reject synthetic events. Native sliders use RangeValue.
  Arbitrary button submissions, raw typing and visual coordinate dragging
  receive no reusable grant.
- The router uses typed targets. It cannot choose between an unspecified
  desktop app and browser tab from free-form intent. No model call is needed.

## Reproduction

Set OPENDIVE_PHYSICAL_VALIDATION to 1 in a non-admin Windows session.
Run each script with the absolute path to the compiled executable.
Use Python with Playwright Chromium, pywin32 and comtypes.

- `python tools/test_routed_batch.py EXE` checks both directions, grant reuse,
  a stale DOM replacement, branch skips and mandatory OCR on disposable controls.
- `python tools/test_batch_picker.py EXE` uses a real Windows file dialog,
  temporary folders, an owned process job and an independent selection oracle.
- `python tools/g3_live_session_test.py --binary EXE` exercises existing sessions.

These are engineering checks. They do not replace independent gate campaigns.
Architecture references include [Microsoft HCU](https://microsoft.github.io/Hybrid-Computer-Use/)
and [CUA Driver](https://github.com/trycua/cua/blob/main/docs/content/docs/cua-driver/quickstart.mdx).
