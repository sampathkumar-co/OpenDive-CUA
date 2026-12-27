# OpenDive focused engineering campaign

## Changes

The professional Workbench design from branch head `827071a` is integrated. The merge preserves the existing broker approval flow, voice timing and Windows communications AEC option. At the smaller test size the compact task toolbar leaves space for the approval and activity panels. The JSON batch control is available when diagnostics are enabled. Screenshots cover the five Workbench tabs, an actual approval, and the independently verified broker result.

A visual workflow node can select the local `hybrid` provider and optionally supply `row_label`. The engine detects flat control boundaries from captured pixels and associates OCR words with a uniquely enclosing boundary. The optional relation requires a unique label to the left at the same row height. The target and anchor OCR are evaluated in one bounded OCR batch, and both must match the approved observation digest and geometry. A missing boundary or multiple eligible targets prevents acceptance. The user's exact action consent, host-issued review ID, full-frame recheck, and independent outcome witness still apply. The local model and configurable remote vision routes remain available for their existing use cases. Gemini Live remains a screen-conversation and voice route.

## Development evidence

A Win32 fixture with an independent click count trained a skill with storage consent. A new fixture process moved the window and controls, then replayed with different target text, row label and outcome witness. The replay graph first transferred a scoped filesystem value into an owned loopback browser field. A separate server ledger observed the exact input event. The native fixture recorded a single click in the intended row, and the visual verifier observed the new outcome witness. No model calls were used in the graph. A third attempt left the duplicate target unresolved and dispatched zero clicks. The first Tk fixture attempt was refused because its child surface had a different HWND from the approved client surface. That result is preserved.

| Development case | Complete wall time | Local perception after capture | Dispatch | Outcome verification |
| --- | ---: | ---: | ---: | ---: |
| Visual training | 789.75 ms | 113.55 ms | 0.56 ms | 172.17 ms |
| Filesystem, browser and moved visual replay | 2,492.99 ms | 118.74 ms | 0.74 ms | 178.89 ms |
| Duplicate with no anchor | 472.21 ms | unavailable | none | none |

Wall time includes the broker and scripted approvals. The perception field includes activity after the initial capture, including the OCR batch and its local review. It is separate from cache or tracking latency. The example proves scoped transfer and verified replay across this fixture change. It does not establish frozen performance or success on arbitrary opaque control families.

## Gate disposition

| Gate | Evidence and remaining work |
| --- | --- |
| G0 | Use the exact-revision locked build CI artifacts and unchanged gate checker. |
| G1 | Independent sign-off explicitly pending. Previous release verified 340 adversarial cases and measured 5.108 ms AppContainer exit p95 under bounded load. |
| G2 | Original native and provider checks remain active. The previous strict provider campaign verified 27/35 and the negotiated path verified 35/35. A diverse real-app 150-trial cohort remains outstanding. |
| G3 | Original browser campaigns remain active. Previous Windows run verified 150/150 fixed cases with dispatch p95 22.759 ms and task p95 305.561 ms. Formal closure depends on G1. |
| G4 | Same-frame hybrid association is integrated, locally verified and abstains on the tested duplicate. Frozen 200-screen grounding and independent compositor evidence remain open. The previous console run missed one short pulse, and both compatible DXGI duplication APIs returned unsupported. No new general presentation claim. |
| G5 | Existing voice runtime and attended scripts are retained. Real human-speaker testing is deferred. |
| G6 | Verified training and parameterized replay passed on a moved and re-launched Win32 fixture. Cross-application learning coverage and frozen scale measurements remain open. |
| G7 | A real broker graph verified owned filesystem-to-browser transfer followed by a visual skill. Existing authenticated graph and safe checkpoint tests remain active. Arbitrary app coverage and frozen holdout tasks remain open. |
| G8 | Integrated design with real screenshots and release installer coverage. Signed distribution requires an authorized signing identity. The exact-revision 8-hour soak remains open. |
| G9 | Development wall-clock measurements are included. Legitimate matched Skydive access and frozen paired evidence are unavailable. |
| G10 | Deferred. |

The frozen thresholds, holdouts, and historical failures remain unchanged.
