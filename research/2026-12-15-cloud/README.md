# OpenDive cloud-only foundation measurement, 2026-12-15

The tested GitHub source revision is `dd7fdad2bde46e3727c36532a9ee8cdad5e6bace`
(tree `8bfc8f9f4632826c424288336ddb85b37421d2ad`). The evidence commit containing
this report is not the tested code revision. The previous experimental logs are
included for context, not pooled into the reported results. Some absolute cloud
paths were redacted; see each artifact hash inventory. The exact-source retest
used its own build directory rather than sharing one across experimental worktrees.

- Host: Debian 13 x86-64, 9 visible logical CPUs (AMD EPYC 7763), 9.7 GiB RAM,
  20 GB workspace disk (18 GB free at inspection). No Windows GUI host used.
- Rust/Cargo 1.100.1 installed into workspace storage. GitHub, crates.io and the
  Rust distribution endpoint were reachable. Dependencies were fetched once;
  tested builds used the locked dependency cache and Cargo offline mode.
- Original code compiled on Linux before changes: 16 Rust tests passed.
  Exact published revision: locked release build; 21 Rust tests passed in
  each feature configuration, 12 Python gate-checker tests passed, zero failures.
- Five 10,000-iteration microbenchmark runs: median of per-run p95s was 71 ns
  for offline planning and 2.946 microseconds for hot disk-cache lookup.
- Separate controlled release CLI benchmark: 20/20 verified local reads,
  median 2.063 ms, p95 3.021 ms, including process startup. Ten additional
  fixture checks matched expectations. Linux release binary 3,903,592 bytes.
  Child peak RSS reported by the launcher was 11,904 KiB; it is not an
  accumulated process-tree, steady-state idle, or Windows target measurement.
- Windows app launch remains disabled in the native adapter until independent
  window readiness checks exist. Linux read/list/exists use a pinned root;
  this doesn't qualify writes, the cache, Windows isolation or cancel latency.

| Gate | Qualification at this revision |
| --- | --- |
| G0 | Linux evidence collected; Windows evidence not verified. |
| G1 | Partial safeguards and regression cases only; no independent review or complete isolation corpus. |
| G2 | Not qualified; needs interactive Windows and native outcome verification. |
| G3 | Not qualified; dedicated browser bridge and matched verification pending. |
| G4–G8 | Not qualified; dependency chain and target-runtime evidence pending. |
| G9 | Not qualified; no paired run against Skydive. |

Do not interpret component timings as task latency or superiority. Acceptance
contract SHA-256 is unchanged: `457028305a54408be9ff977dee597a0cc50bbaccb43bfc08e77fb9885e9905b0`.
