# OpenDive G2â€“G4 development integration

Runtime source commit `11c04b2f1f4d23628e9eee0f19f75e026ee112ff`. Executable SHA-256 `5d036692ad398d8153b5490d219550d7c102a884edfd3176deabc746e1dc5822`.

The release reused MSVC, SDK 22621, Chromium and Rust 1.98.1. Build and tests used `--release --locked --offline --all-features`. The machine has an Intel i5-11400H, about 16 GB RAM and an RTX 2050 with 4096 MiB VRAM. No local model weights were retrieved. The Rust suite passed 218 tests with 11 ignored.

## Verified development behavior

- Six native standard-control writes passed on release2. Stale and replaced targets refused mutation. A legitimate radio selection can transfer WS_TABSTOP between controls. The postcondition now allows the verified radio transition while requiring control identity and binary state agreement.
- One Windows OLE drop copied a unique synthetic payload. Independent destination telemetry observed the correct text and Copy effect. Denied, stale geometry and wrong-payload cases made no application write. The payload token corroborates the visible item. Arbitrary applications can supply different drag data and effects.
- A scoped batch ran browser fill, native checkbox and visual glyph click, followed by an independent API read. The contradictory readback failed the batch. Three scaled icon cases clicked the intended target. Duplicate and absent cases stopped before mutation.
- Six public browser tests passed, including the live anonymous workflow and bounded redirect grant. The popup test uses an owned fixture. Credentialed sessions and OS-level browser egress confinement remain open. Automatic review rejected the earlier proposed bearer-token egress because the exact credential payload and destination were unauthorized.

## Browser measurements

| Metric | Current development result |
|---|---:|
| Verified local synthetic workflows | 150/150 |
| Dispatch p95 | 18.912 ms |
| Navigation dispatch p95 | 22.537 ms |
| Navigation route callback p95 | 6.804 ms |
| Verified operation p95 | 52.882 ms |
| Broker p95 | 91.532 ms |
| Task p95 | 281.812 ms |
| Outside fixture requests | 0 |

Loopback sessions reuse one origin-bound drained connection and keep browser contexts separate. Navigation and route callbacks retain their original timing boundaries. The samples are correlated synthetic workflows.

## Visual capture and grounding

Release2 measured 118.29 FPS, changed-region p95 2.046 ms, GPU readback p95 1.329 ms, delivery age p95 1.367 ms and maximum gap 20.832 ms. All eight persistent tiles appeared. 4 of 32 pulse counts failed. WGC did not prove presentation. The 64 authorized state hints matched 64 notifications, supporting conservative observation invalidation without reconstructing missing pixels. Worker CPU was 3.03 s over 10 s, with 66.8 MiB peak working set and zero retained raw frames.

The offline worker stays resident for the session under the existing supervised process lifetime. It starts with a capability probe. A pinned detector generates review-only regions and reuses an exact matching image. Rust projected 56 actual detector rows and 72 specialized point rows. The detector achieved 8/8 positive full-view coverage at 1280 and 6/8 at 640 on the T4. Localization and semantic identity are separate. Every specialized point configuration guessed on all eight negative cases. The completed CLIP hybrid found 2/22 and 1/22 positives at 640 and 1280. We left model output review-only. The capability probe found no local weights or runtime dependencies. See [specialized notebooks and measurements](../../research/g4_specialized/README.md).

## Readiness

G2, G3 and G4 remain open. The final physical keyboard probe verified nine operations, including Unicode, Tab focus, function keys, menu accelerators and command selection. A stale-scope request was refused. An earlier attempt could not acquire foreground and sent no input. General native menus and unfamiliar applications need independent validation. Cross-window visuals, credentialed browsing, semantic grounding on unfamiliar interfaces and zero missed observable transient changes remain incomplete. The contract and frozen suites remain unchanged. No competitive result is claimed.

Release3 capture in watch-final.log reached 105.23 FPS with 3 transient count mismatches and 0 retained frame files. Two missed pulses each had a WGC timestamp inside the producer interval, and the third had none. A timestamp inside that interval does not establish that the captured surface contained the pulse. The final trace showed no queued frame pairs or duplicate timestamps. The WinEvent channel requested a refresh for each of the three failed windows.
