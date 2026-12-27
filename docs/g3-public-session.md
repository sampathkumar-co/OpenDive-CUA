# G3 public session development evidence

## Rust public HTTPS session · 18 December

The browser CLI now supervises the public adapter using the same Windows job, cancellation checks, 15-second per-operation deadline, bounded frames and explicit worker identity checks as local sessions. Public execution requires a separate flag. No model-generated plan, local browser grant or local origin may enable it.

```powershell
$env:OPENDIVE_PUBLIC_BINARY=(Resolve-Path target/release/opendive.exe).Path
$env:OPENDIVE_PUBLIC_SMOKE='1'
.routing-venv/Scripts/python.exe -B tools/test_public_broker.py
```

For an interactive session run the following.

```powershell
$py=(Resolve-Path .routing-venv/Scripts/python.exe).Path
target/release/opendive.exe browser --session --execute --trusted-public-https --python $py --origin https://www.selenium.dev --allow-url https://www.selenium.dev/selenium/web/web-form.html --session-permissions
```

Review the exact grant and reply y before the worker starts. After ready, send one JSON action per line and answer approval prompts. Ordinary reads can reuse a permission for the observed URL and eligible controls require a pinned DOM identity. Exact source URL drift between replies and approval stops the session. Closing the session ends the network grant. Revoking ordinary action grants does not close the network grant. To stop all traffic, cancel the process.

```json
{"type":"navigate","url":"https://www.selenium.dev/selenium/web/web-form.html","expected_title":"Web form"}
{"type":"read","id":"role:heading:Web form","expected":"Web form"}
{"type":"finish"}
```

Repeat --allow-url for each exact GET address, including API endpoints. Multiple origins are permitted for explicit navigation and API requests. Windows --trusted-desktop-batch accepts a single public origin and preflights the exact grants, including final API checks. Same-origin external JavaScript additionally requires --allow-script with each exact URL and a JavaScript media type. Only permit trusted documents. Page scripts can access visible field values. Embedded assets and script behavior are not independently trusted evidence.

--allow-post authorizes an endpoint for separately approved public_post actions. These actions encode a map of string fields as JSON or URL-encoded form data. They require an exact same-origin verify_url in the read grant, a matching before JSON value, one POST attempt, and a fresh GET matching a different expected JSON value. A lost reply, timeout or mismatch stops the session with an uncertain outcome. The form encoding is a direct endpoint operation. Browser-generated POST, imported credentials, cross-origin subresource access, downloads, redirects and unexpected pages remain blocked. Use explicit navigation to a separately approved final destination.

Browser offline mode, proxy and DNS restrictions, script gates and pinned host fetches reduce network exposure. The Windows Job constrains process lifetime. It does not enforce packet-level egress restrictions. Do not treat the session as an OS network sandbox or use secrets. Public POST tests exercise isolated failure and approval logic only. No live server mutation was attempted.

## Historical standalone pilot · 17 December

Run the following in the existing Windows routing environment with Chromium installed.

```powershell
.routing-venv/Scripts/python.exe -m pip install truststore==0.10.5 playwright==1.66.0
.routing-venv/Scripts/python.exe tools/g3_https_origin.py
.routing-venv/Scripts/python.exe tools/test_g3_public_document.py
.routing-venv/Scripts/python.exe tools/test_g3_public_session.py
$env:OPENDIVE_PUBLIC_SMOKE='1'
.routing-venv/Scripts/python.exe tools/test_g3_public_session.py
```

The final command makes anonymous public GET requests to the Selenium web form, The Internet dropdown and JSONPlaceholder todo 1. It edits synthetic fields in Chromium without submitting a form. Only the test harness grants these fixed requests and operations. Callers of `PublicSession` must authorize the exact URL list and provide an approval function for each action. A trusted policy can evaluate these requests against an existing grant. Browser actions include the source URL in the approval envelope. API requests are separately approved GETs.

The Python adapter uses the existing typed DOM executor with a fresh script-enabled browser context. Chromium stays offline while the host retrieves live main-frame documents, fetch and XHR responses over pinned public IPv4 HTTPS. The same context persists across approved origins. It denies unlisted URLs, subframes, websockets, external scripts and form POSTs. It forwards neither credentials nor cookies and rejects redirects. Each session permits at most 32 exact URLs, 64 host requests and 32 actions. Each response must fit 64 KiB and decode as UTF-8. A failed action poisons the session.

Use only trusted public test sites and non-sensitive inputs. Page scripts and DOM assertions are untrusted. A DOM readback cannot prove a server-side change. Keep external HTTPS separate from the loopback Rust broker pending OS network confinement, process deadlines and an independent security review. DNS and Windows trust-chain retrieval are OS services outside the Chromium route handler. This adapter has no authenticated browsing, general asset loading, remote mutation or production network-isolation claim.

## Windows validation

Python 3.13 initially failed issuer validation on example.com. A verified Windows curl request succeeded and a subsequent Python request also verified. This is consistent with an intermediate certificate missing from the initial OpenSSL trust snapshot. The exact missing certificate was not isolated. Windows now uses truststore when installed to request native chain building. Without it the standard verified TLS context remains in force. The original pinned destination and host verification remain required.

The first live test expected a heading absent from the delivered example.com markup. The test was moved to public web automation fixtures. A later local test reproduced a drag failure when a successful drop reparented the source. The executor now permits containment only during dragend, after the accepted drop. The same distinct pinned source and destination must survive all events. The development test checks the final parent separately. This tests HTML5 DOM events only.

The final local run passed five transport tests, four document tests and four session tests including opt-in network checks. Local logs under evidence/g3-public-development*.log retain the unsuccessful runs. The fourth log contains these individual timings in milliseconds.

| Action | Prepare | Dispatch | Verify |
|---|---:|---:|---:|
| Local navigation | 0 | 22.312 | 15.293 |
| Scroll into viewport | 55.136 | 22.592 | 17.032 |
| Open modal | 82.047 | 27.391 | 40.562 |
| Semantic fill | 31.340 | 7.557 | 13.950 |
| SPA click and delayed witness | 59.858 | 31.425 | 190.322 |
| DOM drag | 49.071 | 120.096 | 41.148 |
| Selenium navigation | 0 | 368.987 | 7.222 |
| Semantic heading | 99.458 | 4.060 | 8.156 |
| Selenium form fill | 22.860 | 9.520 | 10.418 |
| The Internet navigation | 0 | 1163.147 | 25.725 |
| Dropdown | 53.648 | 6.809 | 9.581 |
| JSONPlaceholder GET | 0 | 456.226 | 0.066 |

Historical 2d75cd4 local HTTP navigation p95 was 45.696 ms over 30 navigations, with 30.142 ms p95 in route callbacks. Proxy navigation still took 45.513 ms p95. Removing a Python routing hop alone did not resolve the bottleneck. Callback times can overlap and must not be subtracted from dispatch. Semantic revalidation now checks uniqueness and original handle equality in one browser evaluation, retaining separate visibility and safety checks. Dispatch boundaries still include navigation through DOMContentLoaded. The 25 ms target remains open.
