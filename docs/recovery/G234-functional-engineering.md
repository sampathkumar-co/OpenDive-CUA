# OpenDive functional engineering

## Model review acceptance

With structured desktop goals and visual input explicitly enabled, a
`visual_model` request can set `prepare_click: true`. Select the existing
remote configuration with `--visual-model --visual-input`, or use the
registered local-model configuration with
`--local-visual-model --visual-input`. The regular review request and
exact-frame review cache keep their original behavior. Preparing an
acceptance requires an approved fresh full-window capture and excludes
cached remote reviews. A remote attempt separately asks for upload consent.
The existing optional native goal runs first and ends the request if it
succeeds. Decline, native uncertainty, and execution failure never fall
through to model inference.

The response keeps proposal-only authority. If a semantic target has a
validated box or an eligible typed local point, the broker includes an
`acceptance_candidate`. A client may independently review it alongside the
foreground window. To continue, send a new `visual_model_accept` request
with `approval` containing the exact `frame_sha256_base64` and `target`
from that candidate and a distinct visible `witness` expected after input.
The broker consumes its session-local candidate. It times out after 20
seconds and is cleared by unrelated requests or revocation. An edited
coordinate or digest is refused. The normal consent prompt still authorizes
the exact click.

The click worker independently confirms witness absence, fresh whole-window
frame digest, process identity, geometry, foreground and client hit. It
checks the outcome on two observations. Input is never replayed. Detection
lists, untyped points, absent or uncertain responses, and unsupported
geometry never create a candidate. No inference happens while accepting
the result. Model predictions stay separate from execution authority.
Some applications require hardware input or lack an observable witness.
Those controls are outside this targeted message action's contract.

## Mixed-DPI mapping and provider negotiation

Native window and capture coordinates stay physical until the existing
Windows recipient mapping converts them to message coordinates under the
window's DPI context. The mapping checks client origin and inverse
conversion, and now pins the monitor and recipient DPI snapshot across
dispatch. Missing active-output coordinates, geometry drift, mismatched
origins and changes during dispatch cause refusal. Stable coordinates are
not a substitute for the existing live foreground and hit checks.

Selection requests with a typed missing UIA runtime identity continue
through the existing validated negotiated provider. Unknown failures and
unsupported patterns remain failures rather than fabricated runtime
identities. Existing G2 independence and outcome checks still apply.

## Browser popup and tab scopes

An `open_popup` names the active `from` URL, exact approved anchor `id`,
destination `url`, `expected_title` and fresh context-local `tab` ID.
The private loopback browser requires an exact `target="_blank"` link
with `rel="noopener"`. A context route denies unexpected destinations
while the popup opens. The broker verifies a successful exact GET,
title and absent opener. The popup then uses the same pinned switch and
close operations as an explicit tab. Session cookies live inside the
disposable context. Foreign destinations and unsolicited windows are
refused. The popup path requires browser-intercepted transport, while
public HTTPS keeps its existing grant-based popup handling.

The fixture exercises cookie authentication shared between windows,
a guest view in a new context, same-URL replacement, link substitution,
opener policy, and independent text outcomes. It uses no real account.

    .routing-venv/Scripts/python.exe -B research/g3-frame-read/tab_probe.py <binary>

## Physical evidence

Use the two owned foreground fixtures. The pulse fixture retains the
original zero-miss assertions. Its DXGI sidecar must record output pixels
before the run supports an independent presentation comparison. The
semantic fixture logs producer-to-click and producer-to-verified completion
from the application oracle and accuracy checks. Compare those to the
prior RDC measurements separately from dispatch or perception. Scope or
foreground refusal is preserved as a failed attempt. On this fixture,
one normal activation request is allowed, with no focus workaround or
synthetic activation input.
