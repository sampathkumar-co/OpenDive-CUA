# Measured latency of this repository (2026-12-26)

Revision 97aee55, release build, Linux 6.18 cloud container, 4 CPUs. Shared machine: other jobs ran at the same time. Not Windows, not a model or GUI measurement.

Tests: 49 Rust tests passed, 0 failed (includes the Landlock kernel test).

| What | p50 | p95 |
| --- | ---: | ---: |
| Offline planner | 59-61 ns | 60-66 ns |
| Disk cache recall | 2.3 us | 2.4-2.6 us |
| Whole CLI, dry run | 1.28 ms | 1.48 ms |
| Whole CLI, 1 approved read, trusted mode | 1.47 ms | 1.65 ms |
| Whole CLI, 1 approved read, isolated mode | 1.35 ms | 1.49 ms |
| Whole CLI, 32 approved reads | 3.06 ms | 3.60 ms |
| One read action inside the engine | 5-13 us | 8-19 us |

Bench: 3 runs of 10,000 iterations. CLI: 100 runs each, with approvals piped in instantly (`cli_timing.py SCRATCH_DIR BINARY`; needs `SCRATCH_DIR/ws/a.txt`).

Reading: local execution, isolation and approval plumbing cost about 3 ms for 32 steps. The delay a person feels will come from the model call, typing 32 approvals, and the per-call PowerShell start on Windows. None of those three was measured here.
