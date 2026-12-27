# G2?G4 closure development

## Scoped nested buttons

The desktop-independent loopback browser plan supports `click_frame_button`
with an exact outer `page_url`, one to three ordered `frames` containing DOM IDs
and URLs, the button `id`, a separate text witness `verify_id`, and distinct
`before` and `expected` texts. Each invocation requires exact approval. The
worker pins the iframe chain and inner document, checks the witness, and
dispatches to one concrete browser element. The control must be a uniquely
identified explicit button outside a form. The postcondition must hold in
the same pinned document. The witness node may be replaced in that
document. A failure ends the session. An uncertain action will not be
replayed. The action is scoped to loopback and leaves existing origin
enforcement in effect.

Run the established read fixture and the new owned mutation fixture with
the repository Python environment and the Windows release executable:

    .routing-venv/Scripts/python.exe -B research/g3-frame-read/probe.py <binary>
    .routing-venv/Scripts/python.exe -B research/g3-frame-read/button_probe.py <binary>

## Physical pulse investigation

The attended pulse wrapper has a `--pulse-pixels` option. It requires the
owned 1920x1080 fixture to be foreground and completely inside one
nonrotated output. Desktop Duplication supplies an output surface. The
observer copies two individual texels per known pulse and three white
reference texels into a small staging texture. It checks the window scope
and conservative occlusion before and after the read, rejects masked
protected frames, and retains only a validated one-bit pulse identity, an
all-white baseline, or an unavailable sample. No RGB values, screenshots
or surfaces are written. The observer captures no additional window or
display regions for analysis. [Desktop Duplication](https://learn.microsoft.com/en-us/windows/win32/direct3ddxgi/desktop-dup-api)

The correlator reports output pixels separately from WGC tile transitions
and producer edges. A dark sampled pulse establishes that those fixture
pixels were acquired on the composed-output route. Missing pixels on both
routes leave presentation unresolved. Shared timestamp intervals and frame
coalescing remain timing evidence. This is a development measurement
alongside the unchanged WGC fixture, with the original scoring.

Use the production MSVC/Windows SDK already available for the observer:

    cl.exe /nologo /std:c++17 /EHsc /W4 research/g4-transient-observation/dxgi_timing.cpp /link d3d11.lib dxgi.lib dwmapi.lib user32.lib
    dxgi_timing.exe --self-test

The self-test uses an offscreen D3D11 WARP texture and exercises the same
atlas readback. It does not require an attended desktop.

## Image serialization

`measure_visual_encoding` builds deterministic BGRA frames and measures
the production PNG plus base64 encoding function in release mode. It
writes generated base64 outputs for cross-revision byte comparisons.
Run the same example source on both revisions and supply separate output
prefixes. Its reported time excludes capture, inference, approval and
dispatch.

    cargo run --release --offline --locked --example measure_visual_encoding -- <generated-output-prefix>

## Remote review reuse

A desktop-session remote perception request can set `reuse_review` to true
for a full-window review. Every request still needs a fresh approved
capture. Reuse requires the same window and process identity, physical
geometry, encoded-frame digest and query in the same broker session.
Only validated target and not-found reviews are eligible. The entry expires
two seconds after the original review completes, and repeated hits do not
extend expiry. An intervening operation, revoke, scope miss or session exit
drops the cached review. Cached proposals keep review-only authority.
Hits report zero inference calls and no transmission for the current
request. Live inference and token fields are left empty on a hit.
