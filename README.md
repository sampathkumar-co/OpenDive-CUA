# Evidence for the F1–F16 candidate

Candidate `4e297c344b2c3324cbd8dedc8264e82acf23f212` on `dev/audit-remediation`. The closure matrix, limits and evaluator notes are in `docs/remediation-f1-f16.md` at that revision.

- `manifest.json`: SHA-256 of the unsigned Windows files, and every cohort total from CI run 51299740359
- `ci/`: complete logs of the Linux and Windows jobs
- `local/`: totals and raw evidence of the same cohorts on Linux, plus three seeds of damaged plans
- Windows files: artifact `decision-layer-Windows` of that run, kept until 23 March 2027

Planner replies are scripted. No hosted model and no physical computer were used. The single false completion in each audit rerun is `page-iframe`, whose witness cannot see inside the frame. The corrected copy, which can, passes.
