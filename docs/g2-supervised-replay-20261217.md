# G2 supervised desktop transfer ? 17 December 2026

G2 remains below the 143/150 and 10 ms thresholds. These are published goals. No independent holdout or G1 qualification is claimed.

| Measure | [Prior Windows Server 2022](https://github.com/sampathkumar-co/Opendive/actions/runs/49963281324) | [Updated Windows Server 2022](https://github.com/sampathkumar-co/Opendive/actions/runs/49966502730) | Laptop build 26300 |
|---|---:|---:|---:|
| Verified / 150 | 54 | 69 | 15 |
| Distinct verified / 50 | 18 | 23 | 5 |
| Dispatch samples | 51 | 66 | 15 |
| Dispatch p95 (ms) | 93.146 | 95.576 | 71.490 |
| Flagged false successes | 0 | 0 | 0 |
| Missing rows | 0 | 0 | 0 |

The physical binary was built in debug mode with default features at 4036a07567fa959ecfbae5a4b51482d9451ac34c. SHA-256 b885364bfb0aad5040310ac8f1465dcd09600b2029767561a39c251def3254e7. The hosted control used release mode without default features as in the prior hosted run. The original manifest, verifier, score and gate contract were preserved. Timing samples cover returned dispatches only, and the application mix changed. No end-to-end speedup is established.

## Scope

The Rust/C++ executor now supports an explicit exact-name and role query before resolving detailed identities. It checks the returned role and label again and exposes label and selected state separately. The Python supervisor starts each benchmark process suspended, assigns it to an isolated job before resuming it and allows only verified job members. It examines stable eligible windows and requires one unique control across their combined results. Multiple candidates, lost scope and provider errors fail closed. Only observations can repeat. An action is never retried after dispatch. The supervisor is part of the replay tooling. It does not enable unrestricted application launching in the production CLI.

## Outcomes by application

| App | Prior hosted | Updated hosted | Laptop |
|---|---:|---:|---:|
| WordPad | 3 | 3 | 0 |
| 7-Zip | 9 | 9 | 0 |
| PowerShell ISE | 0 | 0 | 0 |
| Task Manager | 0 | 0 | 0 |
| Resource Monitor | 0 | 12 | 0 |
| Event Viewer | 0 | 0 | 0 |
| Services | 0 | 3 | 0 |
| System Configuration | 12 | 12 | 0 |
| ODBC Administrator | 15 | 15 | 0 |
| Internet Options | 15 | 15 | 15 |

The hosted gains came from four Resource Monitor tabs and the Services standard view. Each passed three times. All previous passing goals remained successful. Hosted failures comprised 66 discovery failures and 15 independent precondition failures. Six of those reads agreed on selected state in the separate typed check but failed the frozen label/value comparison. They remain failures.

The laptop recorded 90 launch failures, 42 discovery failures and three precondition failures. All 150 rows recorded successful cleanup. The expected WordPad and 7-Zip executables were absent (30 trials). Four utilities produced generic launch exceptions (60 trials). A separate launch-only preflight confirmed CreateProcess error 740 for each. No elevation or software installation was attempted. The 15 Internet Options actions passed. Independent read-only probes of freshly owned processes saw only one descendant and no requested tabs in both Task Manager and Resource Monitor. PowerShell ISE exposed two edit fields but no matching frozen editor or console labels. The menu lacked the requested selection capability.

## Verification and remaining work

48 Rust library tests passed, 9 ignored. Eight additional resolver tests cover order, ambiguous controls, delayed discovery, exit and incomplete providers. The laptop evidence directory is named g2-replay-20261217a. Local raw logs stay on the laptop. Follow-up logging records Windows error numbers and descendant counts. These additions were made after the scored run.

Next, test a generic capability-based action planner against independent menu-open and view-change postconditions. Keep the old selector benchmark intact. Investigate restricted accessibility trees separately from nonexistent selectors. Require a deliberately provisioned test environment for privileged applications. No blind input, privilege changes or application-name exceptions.
