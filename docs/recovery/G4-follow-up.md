# G4 development follow-up

## Completed Windows CI at the starting checkpoint

The runtime source for 84cea48 was 11c04b2. The combined Windows build, Rust verification, Windows native fixture, browser fixture and four other checks passed. The provider compatibility workflow verified all 35 negotiated cases and still failed the strict UIA transfer step at 27/35. The unchanged strict path requires provider identities unavailable on the affected virtual controls. The negotiated results covered 26 actual writes and nine verified refusals. WPF negotiation passed 8/8. [Combined workflow](https://github.com/sampathkumar-co/OpenDive-CUA/actions/runs/50453054960) Â· [Provider workflow](https://github.com/sampathkumar-co/OpenDive-CUA/actions/runs/50453055005)

## Transient evidence

The original three misses all had exactly one producer period and no observed tile edge. Two intervals contained one WGC timestamp and the third contained none. The global DWM refresh count advanced once in each interval. Those counts and timestamps do not prove that the window's pulse pixels reached a composed surface. One pulse fell entirely between delivered timestamps. For the other two, the timestamps overlapped the producer interval while the expected pulse pixels were absent from the sampled tile.

The same development schedule was run again at 1080p and 10 seconds. One run enabled an explicit GDI flush on the painting thread before each update returned. Pulse widths, required counts, runtime cadence and existing strict assertions were preserved.

| Run | Capture FPS | Delta p95 ms | Persistent | Pulse misses | WinEvents |
|---|---:|---:|---:|---:|---:|
| Starting release | 105.23 | 1.685 | 8/8 | 3/32 | 64/64 |
| Follow-up baseline | 84.31 | 1.943 | 8/8 | 5/32 | 64/64 |
| Follow-up with GDI flush | 82.57 | 1.980 | 8/8 | 4/32 | 64/64 |

Build activity overlapped the follow-up runs, so this comparison does not isolate the performance effect of flushing. Flushing failed to recover all pulses. In the follow-up baseline, none of the five missed intervals contained a WGC timestamp. With explicit flushing, only one of the four missed intervals contained a timestamp. The optional WinEvent path requested full-frame refresh in both experiments. The count reports observed event hints without claiming pixel reconstruction. No raw frame files were retained. See [all pulse rows](G4-pulse-development.csv).

Reproduce in the existing routing environment from an interactive foreground desktop:

    $env:OPENDIVE_PHYSICAL_VALIDATION='1'
    .routing-venv/Scripts/python.exe -B tools/test_g4_fullhd_watch.py target/release/opendive.exe --sustained
    .routing-venv/Scripts/python.exe -B tools/test_g4_fullhd_watch.py target/release/opendive.exe --sustained --flush-gdi

## Grounding

The audit of recorded real OmniParser and CLIP inference decomposes positive failures into absent detections, ranking errors and margin-gate refusals. At 640, six of 22 positive cases lacked a candidate, ten were misranked, four correct top ranks were gated out and two passed. At 1280, four lacked a candidate, eleven were misranked, six correct top ranks were gated out and one passed. Before thresholding, every negative case at both resolutions returned a ranked candidate. After thresholding, both configurations rejected all 12 negatives. This points to both a detector coverage problem and a larger semantic ranking problem. Loosening the threshold cannot fix a wrong top rank. Reproduce the analysis with `research/g4_specialized/analyze_hybrid.py` and the raw hybrid JSONL.

The alternative uses real Windows OCR on the observed application frame and exact glyph shape plus a bounded spatial relationship. No study labels or expected screen coordinates are inputs to OCR. A physical Win32 fixture tested the independent application click outcome in nine cases. It verified four clicks, one of which disambiguated two identical icons with the nearby label. Five controls made no write, covering a duplicate glyph, absent glyph, missing label, duplicate label and frame mutation between capture calls. The first duplicate-label test fixture placed text on top of another graphic and OCR found only one instance. The fixture was corrected to draw two unobscured labels, and the original run is preserved.

OCR elapsed processing was 24â€“44 ms in the corrected fixture. The two observation calls totaled about 0.41 s for the successful anchored case on a cold worker. This path does not establish the 250 ms end-to-end target or generalization to unfamiliar icons. A user must supply the glyph and visible label. All offline experimental models provide review proposals only. No model weights were downloaded locally.

    $env:OPENDIVE_PHYSICAL_VALIDATION='1'
    .routing-venv/Scripts/python.exe -B tools/test_icon_goal.py target/release/opendive.exe

## G2 and G3 regression

The pre-final build confirmed all six native control writes and both stale/replaced target refusals. It verified all 150 local browser development workflows over 630 operations with zero outside-server requests. Dispatch p95 was 18.079 ms, verified operation p95 50.234 ms, broker p95 87.977 ms and task p95 247.920 ms. The prior 18.912 ms result remains separately recorded. Gates and frozen suites retain the original targets and tests.
