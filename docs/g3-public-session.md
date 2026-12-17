# G3 public session development evidence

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
