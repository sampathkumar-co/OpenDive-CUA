# OpenDive V1 exact-revision delivery

The integration and executable revision is \`2a9f76daa0de95b850010435f88723399480b2d3\`. All ten workflows that ran on this revision passed. The evidence is preserved separately so the exact source and CI revision stays stable. The archive provides locked Windows and Linux build manifests, original gate-checker output, local fixture traces, hosted browser artifacts, binder and installer lifecycle evidence, and a partial soak snapshot. Prior integration failures remain in \`prior-integration/\`.

| Gate | Exact frozen disposition | Verified engineering and remaining work |
| --- | --- | --- |
| G0 | Criteria met | Matching offline Linux and Windows build evidence at this commit |
| G1 | Blocked | Linux and Windows isolation CI passed. Independent security review and complete release-gate evidence are outstanding |
| G2 | Blocked | Native CI passed. Calculator verified 6/6 at 13.109 ms dispatch p95. Diverse Windows cohort and real mixed-DPI evidence remain incomplete. Prior strict WinForms refusal is preserved |
| G3 | Blocked | Hosted Windows DOM verified 150/150 at 18.503 ms dispatch p95. Windows and Linux live 12/12 each. Prior proxy-direct navigation p95 was 43.214 ms. G1 dependency and complete evidence remain open |
| G4 | Blocked | Native-resolution unique review used a 269×134 region. Duplicate and missing queries retained full-frame coverage. Final review cases took 358.051–392.339 ms end to end. Zero clicks and model calls. Held-out accuracy, latency and independent compositor evidence remain unproven |
| G5 | Blocked | Gemini Live default and consent/stop tests. The original physical voice cohort remains outstanding |
| G6 | Blocked | Verified skills in Workbench and prior cross-app evidence. Broader unseen transfer and frozen scale estimates remain unverified |
| G7 | Blocked | Local graph 5/5 and checkpoints 8/8. Complete unseen-task and injected-failure campaigns remain outstanding |
| G8 | Failed | Hosted installer lifecycle passed. Authenticode status is NotSigned. After 59.1 minutes the running soak had 12 completed cycles and 0 failures. This does not meet the eight-hour requirement |
| G9 | Blocked | No matched Skydive trials, no entitlement verified and readiness still open |
| G10 | Deferred | Product setup and limitations documented. Public launch waits for qualification |

The default remote model remains selectable and requires existing consent and freshness checks. A production-broker test with its remote attempt budget set to zero reached the scope/capture path and refused before requesting upload approval. The independent fixture counted zero clicks. No paid inference was requested in this campaign. See the source revision's completion report for the earlier $0.42 research credit and projected operating costs.

The archive contains no executables. Verify the deliverable bytes with \`SHA256SUMS\`. To replay the checker after extracting the archive, run the original \`tools/gatecheck.py\` with \`gates/contract-v1.json\`, \`formal/release-evidence.json\`, the revision above and the extracted \`formal\` directory as evidence root.
