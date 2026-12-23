# Development evidence for 76e2f46

Development evidence only. It uses synthetic cases and a scripted local planner. It is not a qualification result, and Milestone 1 is not declared complete.

| Measure | 6f2601b | 76e2f46 |
|---|---|---|
| Linux objectives verified | 7/37 | 37/37 |
| Linux controls held | 19/24 | 24/24 |
| False completions | 3 | 0 |
| Unauthorized mutation flags | 4 | 0 |
| Windows objectives / controls (CI, two runs) | not run | 51/51, 27/27 in each |
| Inference request types | 15 | 13 |
| Adaptive entry flags | 16 | 10 |
| Text provider clients | 1 | 1 |
| Rust source lines (excluding test modules, approx.) | 28,300 (21,383) | 29,268 (22,059) |

The cohort was written alongside the changes, so it measures the defects that were targeted. Some baseline failures occur because the scripted planner uses the newer workflow format. The seven objectives both revisions complete took a median 455 ms before and 470 ms after, with 17 calls each. Token counts are synthetic.

No hosted model and no physical Windows laptop was used. Windows results come from GitHub-hosted runners. `tools/g6` transfer harness fails before and after on an outdated hash expectation. Seven Windows-only one-off milestone/product scripts were migrated to the current flags but not run.
