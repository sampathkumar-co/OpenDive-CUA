# G4 window events and visual controls

## Event channel

An approved `desktop_visual_watch` with `state_events: true` journals WinEvent callbacks for the pinned process and approved HWND or its child windows. The journal includes supported state, name, value, visibility, focus and selection event types, with QPC receipt timestamps. Receipt time records delivery to OpenDive. The channel retains no accessible text, control identifiers or pixel values. It reports the total and a truncation flag beyond 512 entries. Any scoped event requests a fresh full-window observation. Events and pixel edges are separate evidence. A provider may omit events, and an event does not establish that a pixel state was presented.

The owned 1080p fixture received 64 root state events and one child value event, with zero records for the unrelated same-process window. The 65 journal records were timestamped in receipt order without truncation. All eight persistent visual tiles were observed. Capture reached 91.57 FPS with 1.391 ms changed-region p95 and three missed transient pulses. The first fixture attempted its child notification during capture startup, and that test failed. The revised fixture emits the same control notifications at the first independently scheduled pulse. The original visual assertion still fails on missed pulses.

    $env:OPENDIVE_PHYSICAL_VALIDATION='1'
    .routing-venv/Scripts/python.exe -B tools/test_g4_fullhd_watch.py target/release/opendive.exe --sustained --check-events

## Two-stage semantic grounding

Use `visual_control_goal` in the trusted desktop session with `--goals --visual-input`. The goal supplies a whole-window `capture` scope, an `intent` and a separately observable `witness`. Supported intents are `search`, `preferences` and `refresh`. The corresponding OCR alias pairs are Search/Find, Preferences/Settings and Refresh/Reload.

Candidate discovery segments the approved image independently of the intent. A supported control has a connected, flat-color face, a complete rectangular boundary and space for text or an arbitrary graphical mark. Recognition verifies the intended text on the same approved frame, requires exactly one observed label and one containing candidate, and rechecks the frame again before an independently approved click. It refuses free text, duplicate observed identities, missing controls and stale pixels. The separate witness verifies an outcome after dispatch. No offline model receives click authority.

In newly rendered physical layouts, Search, Find, Reload and Settings reached the independently drawn intended control and produced the expected outcome. Duplicate Search/Find, an absent control and matching borderless text caused zero writes. OCR failed to read the Preferences label exactly and the engine abstained. The development script exits nonzero on this positive coverage failure. Preserve that failure when evaluating recognition. The fixture has no supplied glyph or exact-label input. Results cover only these bounded intents and flat rectangular controls. Arbitrary icon-only identity and unfamiliar custom widget classes remain open.

    $env:OPENDIVE_PHYSICAL_VALIDATION='1'
    .routing-venv/Scripts/python.exe -B tools/test_visual_control_goal.py target/release/opendive.exe

## Regression scope

The existing G2 provider and G3 transport implementations were left in place. This feature adds a desktop-session goal and a separately approved event observation. Frozen test inputs and qualification requirements remain unchanged.

The release passed 220 Rust tests with 11 ignored. G3 verified 150/150 workflows over 630 measured operations with zero outside requests. Dispatch p95 was 18.979 ms, verified operation p95 50.801 ms, broker p95 91.959 ms and task p95 275.654 ms. All six checked native control writes verified. The previous runtime's CI passed the combined Windows build and seven other jobs. The strict UIA provider workflow remained at 27/35.
