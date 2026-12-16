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
