# G5 usable voice milestone: explicit click-to-talk candidate

This is an opt-in half-duplex implementation, not a G5 pass or a replacement for the existing duplex helper. The frozen contract and research baselines remain unchanged.

Build on Windows with PowerShell:

    .\tools\windows-g5\build.ps1
    .\target\g5\voice-ptt.exe --self-test
    cargo test --locked --lib voice::tests -- --nocapture

Start a disposable-workspace dry run:

    .\target\debug\opendive.exe C:\path\to\disposable-workspace --voice-helper "$PWD\target\g5\voice-ptt.exe"

Build the Rust binary first with cargo build --locked. For execution, add --execute --isolated only if supported by the existing isolation policy. The user must still approve the exact action in the console.

- No microphone on launch. Click Listen for a single utterance. The local Windows dictation engine detaches and disposes its microphone input before speaking the acknowledgement.
- Example requests: show files; list files in documents; read file report dot txt; check if report.csv exists. Dictation is constrained by the broker to read-only local paths. Only a narrow English command syntax is supported; arbitrary natural-language planning is not implemented.
- No voice approval, writes, cloud, desktop or cache. Paths are normalized to lowercase for typical Windows workspaces and validated again by existing policy. Review the exact resolved path. Dictation errors, unsupported commands and protocol errors never authorize a new action.
- Stop task emits the existing terminal STOP signal immediately; Ctrl+C remains available. After acknowledgement, Listen for stop opens a new explicit microphone turn. No passive listening, no automatic resume, no claim of mid-playback voice barge-in.
- Only one task per broker session. The helper has a two-minute session limit. Closing the window cancels the session.
- CI checks compilation, predicate tests and existing Rust protocol/cancellation regressions. No microphone or speaker is used by these checks. Manual consented testing on an interactive Windows desktop, including audio hardware timing and dictation availability, remains necessary.
- Full-duplex research is separate: evaluate synchronized render-reference AEC, double-talk and residual echo suppression before replacing any production recognition path.

No new latency or accuracy claim is made. This candidate is not qualified, and G1 remains a dependency.
