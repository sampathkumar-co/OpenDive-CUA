# G4 development checkpoint 1

Base: unified remediation 2df9a67, all seven development workflows passed. Later G2 COM changes stay on their own branch until validated. G5 is deferred.

## Implemented
- Exact 32px RGB tile comparison, bounded to 1920x1080 pixels. No threshold or hash collision can conceal a changed sampled pixel.
- New explicitly approved DesktopVisualDelta observation uses the existing scoped Win32 preview and worker-local baseline. Scope, process identity, geometry and 10-second freshness checked. No raw pixel response, no raw frame files, no input dispatch.
- Synthetic 200-pair 1080p component test with independent expected tiles, edge cases and timing. NOT a screen holdout or capture FPS result.

## Outstanding
- Windows Graphics Capture per-window frame arrival, bounded buffer and continuous event delivery.
- Actual 1080p capture FPS, DPI/monitor/occlusion/transient/protected surface validation.
- Visual model grounding and UIA fusion, independent frozen >=200-screen holdout.
- No qualification claim until G2/G3 prerequisites and all original G4 metrics pass.

The existing preview is downsampled to at most 256 pixels on its longest edge, uses PrintWindow, and cannot prove renderer completeness. This first increment does not replace WGC or authorize visual input. No acceptance threshold changes.

## Checkpoint 2

First CI: generated 1080p tile pairs 200/200, p95 321 us, max 560 us. Existing preview tests 3/3. New native delta tests 0/3 because the worker's second action allowlist rejected the new action. Fixed both allowlists; rerun pending.

Added a development-only native WGC probe using a fresh owned 1920x1080 window, D3D11 (hardware or explicitly reported WARP), two-frame free-threaded pool, event wakeup, staging readback and known-pixel oracle. No monitor capture or raw file retention. Measures actual consumed FPS and copy latency. Hosted WGC support and results are unknown until CI; this is not yet the production capture adapter, the visual model, or gate qualification.

## WGC differential diagnosis

Latest compiled revision c9f3daa failed at runtime with 0x80070057; the uninstrumented report did not identify the API. Existing native delta 3/3, 1080p array comparisons 200/200 (189 us p95). The next revision records API phase, environment, window geometry, composition, hardware device status, and independently tries ordinary 1080p, original tool-window 1080p, and ordinary 640x360. No monitor fallback. Explicit interface IID and compositor synchronization follow the documented per-window interop route; these are candidate corrections, not a proven root cause. Small-window success cannot satisfy 1080p or 60 FPS.

## Visual perception development

The WGC diagnostic compiler failure was caused by the Windows RPC `small` macro; renamed the variable to `small_window`. Added generic bounded exact phrase grounding over recognized words, with duplicate/missing/out-of-frame and large-gap checks. A local Windows OCR probe renders independently positioned GDI text to memory and measures recognition and box accuracy without screenshots on disk. The probe has 24 fixed development cases, not an unseen-screen benchmark; availability of Windows OCR on hosted Server is unverified. No visual mutation or autonomous model claims. OCR is a text route only; non-text perception and native fusion remain outstanding.
