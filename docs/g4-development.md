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

## WGC first successful capture and throughput experiment

25cf86e hosted results: ordinary 1920x1080 window yielded 164 distinct timestamped frames in 4.009184 s, 40.906 FPS, 5859 us copy p95, 163 center changes, D3D11 hardware driver selected, zero raw frame files. Tool-style window failed specifically at CreateForWindow (E_INVALIDARG); small ordinary window started capture but failed timestamp check. Keep the tool denial; do not rewrite arbitrary application window styles. New fixed differential `app_fast` keeps native BGRA row copies and absolute paint cadence; records paint throughput and duplicate timestamps. Equal timestamps are discarded, never counted as extra frames; regression still fails. This combined experiment measures probe throughput only, not production adapter or G4 qualification. 60 FPS not achieved yet.

## Scoped visual perception adapter

0022cee CI passed all four G4 development jobs: OCR 24/24 (40.189 ms p95), 200 generated geometry cases, 200 tile pairs (0.428 ms p95), native deltas 3/3. Same-run RGB 44.455 FPS/5.757 ms copy p95 vs BGRA 43.908 FPS/4.659 ms. Lower copy cost did not improve delivered FPS. Added opt-in `visual-ocr` feature for one-shot per-window WGC + local English OCR + exact bounded phrase grounding. Optional same-scope discovered native target must pass live UIA hit verification. Raw pixels and full OCR transcript never returned or written. No input authority. Source geometry must match physical DWM bounds, protected/foreign/stale windows fail closed. This is a snapshot adapter, not a persistent capture pipeline. Native build/validation pending.

## Integrated adapter initial validation and repairs

0cb3ffd: scoped WGC/OCR 6/7; duplicate count correct, but first center outside expected fixture location. Python passed the combined seed/mode as a single quoted command-line argument, while fixture wcstoul expects a leading digit. Corrected invocation to separate arguments and added independent fixture message for actual x position, asserted equal to the prescribed seed. Geometry assertion unchanged; original failure preserved. All-feature CI failed due to missing MSVC SDK environment; Windows CI now explicitly initializes it, and build.rs can also derive cppwinrt from cc's selected MSVC INCLUDE environment without mixing SDK versions. Cold first perception 261.095 ms; subsequent separate-process samples 10–11 ms. These are not a p95 campaign. Revalidation pending.

## Worker resource reuse

Added worker-thread-local D3D11 device/context and local OCR engine reuse, with lifetime-balanced WinRT apartment. Each approved observation still creates and closes its own capture item/pool/session, checks identity and geometry, and captures a fresh frame; no window, pixels, OCR words or permissions cached. Device loss fails closed. Added ten separately approved same-window warm observations with native geometry and zero-click oracles, explicit reuse flags, and distinct cold/warm timing. This does not eliminate the first cold startup cost or implement continuous capture. Revalidation pending.

## C++20 compatibility repair

29c763d passed all five G4 development jobs. Scoped grounding 7/7; ten fresh same-worker observations median perception 5.116 ms, median capture 71.162 ms, max complete observation 91.946 ms; initial cold perception 317.698 ms. Native delta and OCR regression passed. Windows latest all-feature compiler rejected experimental coroutine STL1011 under C++17. Use C++20 for WinRT components and probes, without suppressing deprecation diagnostics. Ordinary WGC 42.714 FPS; fast BGRA 37.467 FPS, neither satisfies 60 FPS. Revalidation pending.

## Bounded event-driven visual watch

Added `desktop_visual_watch` (opt-in visual-ocr feature), separately approved 250–2000 ms WGC session, two-frame pool, one staging texture and packed BGRA readback into exact Rust tile comparison. Scope and physical geometry checked before, during and after capture; unique timestamps counted, duplicate timestamps excluded. Returns union of changed tiles across sampled transitions, consumed FPS and readback/delta p95, no screenshots or input. All capture state expires at request completion; worker supervision remains the outer deadline. No guarantee of observing transient changes between samples; not yet a 60 FPS or critical-change qualification. Native tests pending.

## Selective perception

83d1498 all eight workflows passed; watch 5/5, observed four controlled changes, 960x544 watch 44.72 FPS, delta p95 0.479 ms. Added conservative padded changed-tile union, no work for unchanged frames, full-frame fallback for large union. New optional region on separately approved OCR request copies only that GPU subregion into staging/CPU and projects word boxes back into physical frame coordinates. Cropped uniqueness explicitly local; no global uniqueness or execution authority. Watch suggestion is not a same-frame guarantee: recapture and separate consent required. Tests cover duplicate labels with one cropped match and exact region geometry. Pending CI.

## Preparation and throughput differential

Selective OCR validated on adc37ca: 7/7 grounding, 5/5 watch; duplicate-label full-frame perception 16.355 ms versus 1.900 ms for 14,400-pixel crop, observed local uniqueness only. Added explicit local resource preparation action using only a synthetic blank image to force lazy OCR initialization. Test measures preparation separately and includes its cost in total first observation; moving initialization earlier does not claim elimination of cold cost. Added WGC probe matrix Windows 2022/2025 and high-resolution timer differential, compositor rate and adapter reporting. `app_timer` uses full-frame BGRA readback; `app_ceiling` copies one center pixel only to isolate delivery ceiling, explicitly not a 1080p throughput qualification. Timer is scoped to disposable probe lifetime, not production. CI pending.

## Non-text reference grounding

Baseline e52af6d all eight workflows passed; 1080p full-frame probe 60.730 FPS on Server 2022 and 42.495 FPS on Server 2025. New opt-in desktop_visual_reference shares the scoped one-shot WGC path with OCR and accepts a caller-supplied bounded 8–64 px RGB reference, optional crop, exact same-scale matching with exhaustive origin scan and bounded work. Duplicate references remain ambiguous. No semantic identity, scale/theme invariance, action authority or remote image upload. 300 generated translation/duplicate/near-match tests are component evidence only. Native fixture validation pending. A general vision model and independent screen holdout remain necessary.

## Multimodal model interface

048ae49 all eight workflows passed, native references 6/6 and generated 300/300. Stop expanding custom recognition algorithms; use model reasoning for unfamiliar visuals. Default gpt-6-luna (cost-oriented), explicit gpt-6.2-sol alternative, fixed OpenAI Responses endpoint, no automatic escalation. New visual-model session flag and two separate approvals: capture then external upload of the scoped WGC crop/full window. Lossless PNG in memory with 320 KiB compressed cap; request smaller region on overflow. Desktop worker has no API key; supervised separate network worker, no tools and store=false. Strict bounded normalized box proposal only, never execution or success. Image omitted from desktop-session output; no raw image files. Visible sensitive content may still be captured and uploaded only with explicit approval; no claim of redaction. Model accuracy/latency not yet measured. Unit tests use synthetic response fixtures, not live inference. G7 autonomous loop deferred.

## Physical laptop probe DPI correction (2026-12-16)
Pinned e6be936 probe on actual ASUS TUF F15: local OCR component 24/24, p95 17.782 ms, no raw files. Four 1080p WGC variants failed at capture item geometry; reported screen 1536x864, logical window 1920x1080, compositor ~144 Hz. Probe lacked production adapter's per-monitor physical DPI scope. Add physical DPI guard and independent DWM/item size logs; still require exact requested physical geometry and unchanged pixel oracle. Upload pinned executable and digest before hosted runtime trials for reproducible laptop testing. Physical FPS not yet measured; no acceptance change.

## Frame delivery interval experiment
Physical DPI-corrected RTX 2050 probe: 47.831 FPS full BGRA readback, 47.950 FPS single-pixel ceiling; foreground visible launch 47.877 FPS, 4.335 ms copy p95. The near-identical ceiling suggests frame production/delivery rather than copy alone. Add one fixed app_interval differential using documented WGC MinUpdateInterval (WinRT build 26100+) with runtime property check and 8 ms request; record actual/default interval, keep existing modes, identical full-frame pixel oracle and 1080p geometry. No setting or display changes. No production promotion or 60 FPS claim until actual measurements. API reference: https://learn.microsoft.com/en-us/uwp/api/windows.graphics.capture.graphicscapturesession.minupdateinterval

## Physical interval result and production watch candidate
On Windows 11 build 26300 / RTX 2050, hash-verified 969ed4f probe foreground paired test: default 16 ms requested interval delivered 47.987 FPS at 1080p; setting 8 ms delivered 72.245 FPS (289 distinct frames / 4.000276 s), full BGRA readback p95 3.790 ms, zero raw files, 288 changed centers. Paint rate 124.991 Hz; no duplicate timestamps. Preserve the sub-60 baseline. Port the capability-checked interval to bounded production watch with actual interval telemetry; no one-shot capture changes. Add fixed 30-second app_sustain probe with minimum complete 1-second throughput and below-60 count. This is not evidence of production watch throughput or independent visual holdout until retested. No gate contract changes.
