# OpenDive Windows development review · 17 December 2026

**G2, G3 and G4 remain open.** The [21-row audit](G234-matrix.csv) preserves the original operators and targets. No changes to frozen suites and no formal qualification. The GitHub recovery branch automatically runs provider development trials on native code changes.

## Reproduce the release

Runtime source ca9371e42578e659f36f70ea362710b29ca8eeda. SHA-256 4ce184aedab62962d5a57c7ea220bc144a9b8f3d1b96a9b3f780fe395c7c18cc. Windows Build Tools 2022, MSVC 14.44, MSBuild, SDK 10.0.22621.0. Only the compiler component and one SDK were requested. Microsoft includes mandatory dependencies and bundled SDK components. No Visual Studio IDE, optional workload, second SDK or local weights were requested. The bootstrapper was removed. Use the existing environment with Chromium for browser execution.

    $env:Path="$HOME\.cargo\bin;$env:Path"
    $env:RUSTUP_TOOLCHAIN='1.98.1-x86_64-pc-windows-msvc'
    cargo build --release --locked --offline --all-features
    cargo test --release --locked --offline --all-features

204 passed, 11 ignored, zero failed. First compilation failed because the SDK lacked the projection for MinUpdateInterval. The adapter now checks runtime availability and queries the published [IGraphicsCaptureSession5 ABI](https://github.com/microsoft/windows-rs/blob/master/crates/libs/windows/src/Windows/Graphics/Capture/mod.rs). Local evidence files in the supplied archive use the names below. Earlier binaries and failures remain in the checkout.

## G2 and routing

Final native-verified.log shows two WinForms selections and three logical edit chords with native state readback. Dispatch ranged from 48 to 907 microseconds. A disabled owner refused mutation. Three genuine root runtime properties agreed with direct IDs and the independent client. The virtual items returned empty IDs and an unsupported property. No direct-missing, property-present provider was found. [CI provider run](https://github.com/sampathkumar-co/Opendive/actions/runs/50119290832) at 10f691f failed strict UIA at 27/35. Negotiated execution verified 26 writes and nine refusals. Retain the strict failure. See [provider details](../g2-provider-development.md).

The batch resolver ranks equivalent text and toggle operations using successful recent measurements. Absence before dispatch permits fallback. An uncertain mutation stops execution. Successful sample counts are limited evidence of reliability. Routes still require offered scopes. Cross-window native drops, general keyboard combinations, automatic handling of arbitrary menus, file pickers and modal chains, and broad application coverage remain incomplete. Explicit foreground pointer injection requires prior focus, exact cursor position and a separate approved action. It is untested on genuine applications and is never automatically retried.

## G3

Final-live.log verified 12/12. Final-local.log verified 150/150 local fixture workflows, 30 distinct goals in five batches. A second-task denial passed and no outside-server requests were observed. The fixture is synthetic. Of 630 operations, 150 were navigations. Original dispatch p95 was 33.398 ms, verified p95 54.359 ms, broker p95 110.986 ms, task p95 270.527 ms. Navigation dispatch p95 was 39.826 ms and its route callback p95 27.505 ms. The intervals overlap. Earlier build 63b1a10f measured proxy-direct dispatch p95 37.876 ms. No timing boundaries changed. Standalone broker assertion on Windows requires Linux. See [public session tests](../g3-public-session.md).

Windows trust chain retrieval resolved the issuer failure without disabling certificate checks. A trusted Python session exercised authorized public HTTPS forms, dropdown and JSON GET with an offline Chromium context and a host fetcher. External scripts, POSTs and redirects remain restricted. Full OS egress isolation, general authenticated workflows and unified public HTTPS routing through the Rust CLI remain open.

## G4 physical validation

The original drag and dpi.log both delivered (434,86) instead of a point in the destination. Converting and round-tripping in the recipient context alone did not fix it. Sending the mouse message in that context delivered (542,107) with identical geometry. No target rectangle changed. The 1107f642 build passed receiver.log, aware.log and moved.log, each 6/6. The final build passed final-dpi.log 6/6, including drag, wheel, click, Unicode, existing-witness refusal and browser preference. The system has one 120 DPI display. The unaware client reports 96 logical DPI. Negative origins and resized windows were exercised. Other display scales, live monitor migration and genuine hardware input were not tested. Targeted message results do not establish hardware equivalence.

Final visual dispatch took 0.572 ms click, 1.024 ms drag, 0.693 ms wheel and 0.839 ms typing. Corresponding witness verification took 247.426, 221.526, 254.490 and 240.245 ms. This excludes initial grounding and cannot establish perception p95.

| 10 s trace | FPS | Delta p95 ms | Readback p95 ms | Persistent | Pulse count mismatches / 32 |
|---|---:|---:|---:|---:|---:|
| sustained, 8 ms |72.30|2.124|3.900|8/8|3|
| repeat, 8 ms |72.16|1.861|3.928|8/8|8|
| fast1, 5 ms |98.79|2.504|3.227|8/8|5|
| fast2, 5 ms |100.80|2.753|3.437|8/8|6|
| fast3, 5 ms |102.48|2.824|3.576|8/8|3|

All five transient assertions failed. The faster cadence improved throughput but still left up to 20.833 ms between samples. The producer can change twice between frames. Thirteen one-period pulses disappeared and one eight-period pulse registered four edges instead of two across the final three runs. The overcount cause remains unresolved. Worker CPU ranged from 4.03 to 5.08 seconds per 10 seconds and lifetime peak working set was about 70 MiB. Zero raw frame files were reported. Short continuous runs do not establish long-term stability.

## GPU grounding

See [notebooks, candidate review and exact measurements](../../research/g4_gpu/README.md). Two private T4 runs produced 80 development rows. Running the Rust g4_review example on measurement rows with an expected field yielded 24/48 valid proposals in the first run and 11/32 in the second. The reviewer intentionally exits nonzero on malformed records. Of eight points accepted at the confidence threshold, seven were inside the expected box and one was wrong. Abstentions and invalid generations remain in the denominator for model evaluation. No inference-directed desktop mutation was authorized. Neither model is suitable for unattended execution. No local weights were downloaded. Local capability discovery reported missing packages and no cached configuration. The 4B NF4 peak exceeded the laptop GPU's 4 GiB. Remote production latency, real interface generalization and the frozen holdout remain unverified.
