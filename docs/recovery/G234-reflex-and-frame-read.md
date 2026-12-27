# G2–G4 reflex and browser engineering

This development checkpoint starts at 1fe5811feaceb18752be4794dc5beb7b1041e0e9. The original gates, holdouts, and qualification assertions remain in place.

## Local visual tracking

On Windows with the visual feature and desktop-session goals enabled, send the track_enroll request with a goal containing a whole-window image scope and an exact visible label. Enrollment takes an approved local capture and independently resolves the label by whole-window OCR on the same frame. It admits one bounded, nonuniform reference that occurs exactly once. An active broker session retains one track, its previous frame in memory, and the last successful observation time.

Send track_observe to refresh the track. A matching image digest reuses the previous unique match. A changed image is scanned for the exact same-scale anchor across the new window extent. It is possible to retain identity after the window moves, resizes, or changes outside the anchor. The tracker reports tiles overlapping the old or current target and remaining changed tiles at the capture resolution. Tile proximity does not establish semantic relevance. It reports geometry changes and leaves tile counts unset when dimensions differ. Missing, duplicate, visually altered or scaled anchors end the track. No coordinates are guessed. An observation expires after 20 seconds without successful tracking. Interleaved broker operations and revocation discard the track.

A track_activate request supplies a fresh independent outcome witness and requires the existing visual-input session opt-in. The tracker observes again and requires a fresh unique OCR label with exactly the tracked target bounds, window geometry and capture digest. The existing broker separately approves the exact click. Its worker rechecks foreground, current pixels and the witness before and after dispatch. The track is consumed before activation. Failure after dispatch ends the attempt without replay. The review output has no execution authority, and activation does not consult a model.

Example request bodies:

    {"request":"track_enroll","goal":{"scope":{"window":{"handle":123,"pid":456,"class":"OwnedFixture","name":"Preview"},"process_created":12345},"label":"Expand preview"}}
    {"request":"track_observe"}
    {"request":"track_activate","goal":{"witness":"Preview expanded"}}

The client supplies observed window and process identity values. The broker labels its tracker timings separately from worker capture and dispatch. The tracker still needs development validation on physical windows, separate DPI changes, and icon-only or changing glyphs. This path has no background capture or simultaneous multi-window semantic state. The existing window-state journal remains a distinct event signal.

## G2 provider compatibility

The raw provider campaign has eight repeatable WinForms TabItem and ListBoxItem failures where the UIA provider supplies an empty or unavailable runtime ID. They fail before input. UIA runtime IDs are opaque and can be recycled. CompareElements compares live UIA elements, and its use does not supply a missing identifier. IAccessibleEx can provide a provider-defined runtime identifier. The client cannot require a provider to implement it. Name, AutomationId, HWND and an index alone do not establish a stable identity for every virtual child. [UI Automation identity guidance](https://learn.microsoft.com/en-us/windows/win32/winauto/uiauto-usefortesting) [IAccessibleEx runtime identity](https://learn.microsoft.com/en-us/windows/win32/api/uiautomationcore/nf-uiautomationcore-iaccessibleex-getruntimeid)

The existing negotiated path validates eligible Win32 and MSAA identities through their separate typed contracts and independent postconditions. The previous exact-source campaign verified all 26 mutations and nine refusals. The raw campaign remains visible at 20 verified mutations, seven verified refusals and eight failures. This checkpoint leaves the G2 negotiation and its assertions intact. Representative application dispatch against the original 10 ms requirement remains open.

## G3 nested reads

The browser plan's read_frame_text action verifies exact expected text in up to three nested same-origin iframe documents. It binds the outer page URL, ordered exact iframe DOM IDs, exact frame URLs, final target ID and expected text to one approved action. It refuses ambiguous iframe or target IDs, detached or changed frames, foreign origins and ineligible input targets. It returns only verification metadata. The browser route and origin confinement remain in use and the read makes no mutation.

The runtime continues to support its existing popup and navigation routes and guarded API operations. This addition is confined to loopback. Authenticated browsing, generalized multi-tab sessions and nested-frame mutation remain open.

## Remote perception telemetry

The review adapter returns the requested effort and the separately reported effort when the provider documents a response field for it. Unknown effective values remain null. Response-header delay and complete inference time are distinct. The OpenAI Responses adapter accepts an optional streaming setting. It records the first nonempty text delta and only releases a proposal when a complete response arrives and passes the existing parser and schema. Failed, truncated or oversized streams end without a proposal. The other adapters retain blocking mode and reject an unsupported streaming request. Existing token accounting, credential boundaries, and explicit fallback remain in effect. Replay tests use deterministic protocol messages. No paid or benchmark inference session ran. [OpenAI Responses streaming events](https://developers.openai.com/api/reference/resources/responses/streaming-events)

## Transient capture

A physical retry used the unchanged owned full-HD probe and its regular foreground wait. It ended before capture because the fixture could not acquire foreground focus. Historical evidence therefore remains the basis for the 15 unresolved single-period misses. WGC can provide compositor sample timing. Sample timestamp overlap alone does not prove the target pixels appeared. Desktop Duplication exposes desktop update timing and accumulated-frame counts and can be a complementary, explicitly scoped measurement. Coalesced desktop frames also do not prove all intermediate content was acquired. No alternative capture measurements or pixel-level presentation claims are made here. [Windows foreground rules](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-setforegroundwindow) [DXGI desktop frame metadata](https://learn.microsoft.com/en-us/windows/win32/api/dxgi1_2/ns-dxgi1_2-dxgi_outdupl_frame_info)

The separate [provider checkpoint](G234-provider-integration.md) and [frozen requirements matrix](G234-current-matrix.csv) cover additional remaining requirements. Final optimization and qualification remain pending.
