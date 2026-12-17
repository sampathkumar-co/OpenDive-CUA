# Session permissions

The default remains exact consent. These options are experimental and off by default.
They change how a trusted operator grants consent. Policy, worker isolation, action
budgets, cancellation, fresh target checks and outcome verification still apply.
A failed or uncertain dispatch ends execution without automatic replay.

## Interactive protocol

Append `--session-permissions` as the final argument to a Windows
`desktop-session --execute --trusted-desktop-session` invocation (including
optional goal flags), or use it with `browser --execute --session
--trusted-local-browser --origin http://127.0.0.1:PORT --python ABSOLUTE_PATH`.

Only a trusted operator or trusted UI may control stdin. The existing protocol
multiplexes requests and replies. Never pipe raw agent, webpage, OCR, file or
model output into it. A client must parse proposals into typed actions, display
escaped action and scope details to a human, and send consent only in response
to a live approval request. Anyone controlling stdin can approve actions.
There is no separate authenticated consent channel in this version.

* When an approval request contains `session_option`, send the line `session`
  to authorize that scope for the remaining invocation. Send `y` for one
  action. Other answers stop execution. Without an option only `y` works.
* A matching action emits `permission_used` with the action and scope.
  Do not send a reply. Wait for the ordinary result. The permission event
  precedes dispatch and proves neither execution nor success.
* Send the literal line `revoke` between requests to clear all grants.
  Wait for `permissions_revoked` before the next request. Desktop revocation
  consumes one input frame. In a browser session send an action after the
  acknowledgement. The worker sequence stays contiguous.
* Use Ctrl+C to stop during a workflow. Revocation does not undo an action.
  Permissions die with the session and are never saved to disk or cache.

| Grant | Authority |
| --- | --- |
| observe_window | Selected local UIA, document and visual reads, including visible content, in one window pinned by handle, PID, process creation time, class and title |
| scroll_window | UIA horizontal and vertical scroll transitions in that pinned window |
| click_checkbox | Both states of one named UIA checkbox with full runtime identity |
| type_exact | One short, single-line value on one pinned UIA edit control |
| set_slider | One specific value on one pinned UIA slider |
| browser_control | One exact checkbox, plain text fill or HTML5 drag contract on the same DOM nodes and URL |
| launch_scoped | Repeated launches of one existing ScopedApp enum value |
| browser_read | Observe and read within the approved local origin |
| browser_navigation | Open and navigate anywhere on that local origin, including query strings |

Use navigation grants only for trusted disposable sites where arbitrary GET
requests are safe. A navigation can cause side effects. Do not grant this
capability for sensitive endpoints. Session grants do not authorize API calls,
uploads, browser submissions, arbitrary UI input, visual clicks or wheel
events. A control can execute a command or submit data. Exact confirmation
still applies to unsupported effects. No new shell or administrator route exists.

Use these grants only for controls whose effects you trust. The broker cannot
infer a payment or shell command from an arbitrary event handler. Granting
a checkbox allows both native states even if its surrounding page changes.
Browser grants use explicit DOM IDs and reject form controls inside forms,
autocomplete fields and contenteditable areas. A fresh document or replacement
node invalidates reuse. The broker never retries a refused or uncertain mutation.
See [conditional batches](conditional-batches.md) for scope and examples.

## Workspace plans

For example, run `opendive WORKSPACE --execute --trusted-workspace --plan
PLAN.json --session-read --session-create`. Use either flag independently.
Existing isolated mode restrictions also apply when using `--isolated`.
Only explicit local workspace plans qualify. The CLI shows the workspace and
its filesystem identity. Read consent covers list, exists and read for that
plan. Create consent covers the displayed ordered directory and small file
creates once each. Payloads over 200 characters keep individual two-stage
review. Declining either grant stops before dispatch. No overwrite or delete
authority is introduced.

## Checks

Run `cargo test --locked --offline --no-default-features --features visual-ocr`.
For the disposable Windows smoke test use the project Python environment
with pywin32, Playwright and its Chromium installed. Set
`OPENDIVE_PHYSICAL_VALIDATION=1` for the process and run
`python tools/test_session_permissions.py PATH_TO_OPENDIVE_EXE`.
The smoke test checks IPC and worker responses. It does not establish
real-application coverage or gate qualification.
