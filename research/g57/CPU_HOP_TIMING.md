# Per-hop CPU preflight

Internal Linux CPU environment has 5 visible logical cores, 30 GB free, NumPy available; GitHub/PyPI DNS resolution unavailable, no LiteRT weights/runtime. Locally ran 8/8 tests in 0.023 s (7 timing unit tests plus instrumented adapter integration with test doubles). This verifies queue arithmetic, deadline boundary, nearest-rank percentiles, lifecycle, clock validation, and exact output equivalence under test doubles. It does not measure real neural inference.

Local SHA-256:
- g57_timing.py: 6e600a9c7bc44b80ed85c7639414f995be1616f2c4f0c2e0f69d21e23cfe53f8
- test_g57_timing.py: a62736e8f10ba3986927c5cfd11d6ae3b86df8c451cc07d4a0410673381ebdd1
- g57_dtln.py: 9d2dbc458c214ae5383179fc2a7a69e78ada87311e368ec6bc154df0c7d98f1d

The 128-sample hop is 8 ms. The five existing real-model synthetic CPU preflight trials now log per-hop p50/p95/p99/max, processing over budget, serial queue debt and completion deadline misses. This models a serial processing queue only, excluding device, worker scheduling, and semantic recognition. No acoustic criteria, model weights, or holdout changed. The instrumentation is optional and disabled during the full paired replay.
