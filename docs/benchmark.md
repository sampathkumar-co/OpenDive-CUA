# Benchmark protocol

Measure complete verified task success, wall-clock latency, model requests, cost, peak RSS, storage growth, failure recovery and accidental side effects. Compare equal tasks, hardware, permissions, model capability and success criteria.

Freeze at least 30 tasks spanning filesystem, office, browser and desktop, plus a held-out set of unseen workflows. Run each multiple times with cold and warm caches separately; record p50/p95 and failure rates. Do not discard timeouts or failed tasks. Compare against a visual-only baseline, a deterministic-only baseline and Skydive when access is available. A routing microbenchmark is not an end-to-end comparison.

Acceptance targets, not results: no unauthorized effects in adversarial tests, at least 95% success on supported deterministic tasks, bounded learning storage, and lower latency on successful matched tasks without a reliability regression. Cross-platform CI does not validate live Windows GUI behavior.
