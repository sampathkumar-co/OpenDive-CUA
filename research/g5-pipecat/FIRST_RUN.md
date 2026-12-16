# First Pipecat CI and repair

Run [49732865099](https://github.com/sampathkumar-co/Opendive/actions/runs/49732865099), 1c6cbe7337c678a3f0e1b4c2b1971cf375180f58:
- Adapter tests 6/6 and installation successful.
- Unmodified upstream suite failed during collection: tests/test_silero_vad.py imports soxr, absent from installed extras. No local model download, inference or browser test occurred.
- Existing Windows protocol 5/5; 100/100 pending-approval cancellations, p95 31.628 ms; 100 active worker trials completed. Broker fixture 4/5, approved trusted-workspace read returned OS error 5; injected fixture stop to process exit 71.8781 ms.
- The error is after approval and not evidence against Pipecat. Exact source within the reduced-token/filesystem operation is unknown.

Repair: install the upstream soxr extra and run pip check; retain all upstream tests unchanged. Add contextual errors for worker token, workspace opening and pinned-file operations, preserve error chains across worker IPC and engine dispatch. Add separate approved isolated voice read and direct typed read controls for both modes. Do not grant ACLs, remove reduced token, bypass isolation, change approval, or silently substitute successful modes for the failing trusted-mode test. These changes are diagnostic, not a proven access-denied fix. All new tests require CI; no hardware or gate pass asserted. No other branch modified.
