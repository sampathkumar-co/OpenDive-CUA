# RDC capture and engineering follow-through

The supplied RDC logs record 32 WGC pulses, 64 pulse edges and all eight
persistent changes. The full-HD capture produced 1,389 samples at
138.888 FPS with 1.412 ms changed-region p95, 1.025 ms device readback
p95 and zero retained raw frames. Seven leading WGC tile edges arrived
with sample timestamps at or after the corresponding producer falling
marker. Producer callbacks, sampled window pixels and independent
composed-output pixels have separate meanings.

## Independent output observation

The original RDC sidecar returned 0x887A0004 (DXGI_ERROR_UNSUPPORTED)
at DuplicateOutput. Its device had already been created on the adapter
enumerated for the matching monitor. The old trace lacks the monitor
mode, driver/device identity and session protocol fields required to
pinpoint the unsupported scenario. The Microsoft contract distinguishes
this result from invalid adapter/device arguments, access denial and a
disconnected session. [DuplicateOutput](https://learn.microsoft.com/en-us/windows/win32/api/dxgi1_2/nf-dxgi1_2-idxgioutput1-duplicateoutput)

The development observer now emits current WTS session, output mode,
adapter flags and device-to-output validation. An unsupported legacy
call permits one DuplicateOutput1 attempt with BGRA8 on the same device
and still-approved output. Other failures are terminal. Both attempts
are recorded. The observer retains its existing foreground, coverage,
occlusion and protected-content checks. It also checks the fixture's display affinity and cloaked state before acquisition and after readback. An empty capture emits an unavailable result. WGC remains scoped to the owned
window and continues even when DXGI is unavailable. The correlation
tool can parse the original RDC error and retain all 32 WGC observations
as independently unverified. [WTS session protocol](https://learn.microsoft.com/en-us/windows/win32/api/wtsapi32/ne-wtsapi32-wts_info_class) [DuplicateOutput1](https://learn.microsoft.com/en-us/windows/win32/api/dxgi1_5/nf-dxgi1_5-idxgioutput5-duplicateoutput1)

Run the metadata correlator against the WGC and DXGI logs. The producer
journal must have the matching DXGI stem and a .producer.json suffix.
No frame images are needed.

    python -B research/g4-transient-observation/correlate.py <wgc log> <dxgi log>
    python -B research/g4-transient-observation/test_correlate.py

## Scoped reflex and identity recovery

A one-shot reflex now recognizes the trigger and target in one captured
OCR batch, bound to the watch's final digest and geometry. This eliminates
the separate reference capture and repeat target OCR from the reaction
path. Mixed-frame OCR rows invalidate the request. Trigger appearance,
a scoped sampled pixel change and distinct approved click coordinates
remain required. The worker still checks witness absence, independently
re-captures and matches the full frame immediately before dispatch, and
independently verifies the previously absent outcome twice. Telemetry
separates witness absence, frame recheck, native dispatch and outcome
verification. Scope or identity uncertainty consumes the one-shot
request, without replay.

For ordinary observations, a known native-backed icon that lost its
visual candidate can recover through the original exact UIA identity.
The worker reads the physical rectangle twice, requires an unchanged
identity and checks that the center still hits that foreground control.
The broker maps only fully contained bounds into the captured window
using checked physical offsets. This supports review of relocated and
resized native controls. It does not create an identity for opaque
icons or authorize input.

## Scoped browser tabs

Private loopback plans can explicitly open, switch and close secondary
tabs with `open_tab`, `switch_tab` and `close_tab` actions. The active
URL and destination or return URL are named in every tab action. The
broker requires exact approval. The worker keeps at most four tabs in
one disposable browser context, pins inactive tabs to their documents,
and drops old per-element pins on a switch. Unexpected popups, foreign
origins, redirects and same-URL replacement of an inactive document
still fail closed. Existing public HTTPS grants are unchanged.
The owned fixture verifies cookie-backed tab state, context isolation,
same-URL replacement refusal and a foreign-origin refusal.
