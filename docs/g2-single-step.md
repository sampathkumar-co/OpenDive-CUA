# G2 single-step Windows transfer check, 17 December 2026

Executor fe18eda, debug binary SHA256 5867158824BEBA8AE7B14A223A4930305EAE41AA81118C8F7B5C6F58C3D1AABC. No executor changes. Each case launches a fresh disposable WPF process. No screenshot, model, task decomposition or navigation route is supplied or required.

The goal supplies the exact accessible name and UIA role, plus a replacement value for edits. Each family uses three positive seeds and one duplicate-name negative. Seeds vary IDs, labels, nesting, distractors and order. A button shares the target label. The independent ID check occurs after resolution and before dispatch. Positive results require worker verification, a separate UIA client and one matching WPF event. Negative cases require two matches and refusal before dispatch.

The initial fixture attempt was interrupted due to unsupported tab event wiring and an ineligible owner created by hiding the window from the taskbar. The corrected fixture uses parent selection events and normal window ownership. All results in g2-single-step.jsonl come from the full corrected run.

All 12 single-step actions passed (three each for tab selection, list selection, text replacement and combo expansion). All four duplicates were refused. Each positive involved a fresh worker and one mutation. Nearest-rank p95 was 58.292 ms across 12 dispatches, over the 10 ms target. These are generated WPF cases only. They do not establish cross-application coverage, paraphrase handling, stale-target safety or formal qualification. Keep the frozen 150 score separate.

To reproduce on a dedicated Windows desktop with the existing replay dependencies, build target/debug/opendive.exe, set OPENDIVE_PHYSICAL_VALIDATION=1 and run python -B research/g2-holdout-v1/transfer.py. Windows may appear during the test.
