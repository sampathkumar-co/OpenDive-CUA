# OpenDive — Rust AI Computer Use and Desktop Automation

A Rust-first hybrid computer-use runtime. The objective is lower latency, predictable execution, bounded memory, and verifiable outcomes, not copying a screenshot-clicking interface.

OpenDive is an open-source AI computer-use project by [sampathkumar-co](https://github.com/sampathkumar-co), exploring a low-latency alternative to OpenAI Skydive. It combines structured native execution, optional language-model planning, and action verification. The project is under active development; it does not yet claim feature parity or benchmark superiority over Skydive.

Official repository: [sampathkumar-co/Opendive](https://github.com/sampathkumar-co/Opendive).

Project website: [OpenDive](https://opendive-project-site.vercel.app/).

## Run
Install stable Rust. Use an existing test directory, never a sensitive folder.

    cargo test --all-targets
    cargo run -- ./sandbox --intent "list"
    cargo run -- ./sandbox --execute --trusted-workspace --intent "list"
    cargo run -- ./sandbox --execute --intent "mkdir notes"
    cargo run -- ./sandbox --execute --trusted-workspace --desktop --intent "inspect desktop"

Dry run is default. Every action needs interactive confirmation. Execution requires either --isolated (Linux Landlock ABI 4+ with seccomp, no cloud/desktop/cache or nested mutations) or --trusted-workspace (not hostile-workspace isolation). Launch is disabled pending window readiness verification. Desktop access is separately opt-in. Use --cache with a dedicated directory outside the workspace to enable read-only workflow caching. Use --cloud only when you intend to send the instruction to the configured provider; set OPENDIVE_API_KEY and OPENDIVE_MODEL in your environment. No key belongs in this repository.

## Implemented in source
- Typed action schema, strict preflight, deterministic routing, per-step verification and fail-stop execution.
- Workspace list/read/exists/create/mkdir, no overwrites, path restrictions and bounded reads.
- Windows UI Automation inspection and allowlisted application launch; process creation is verified, window readiness is not.
- Optional model-to-plan adapter and offline intent planner.
- Scope-specific, single-writer cache with a 1 MiB payload budget, 500-entry and 16 KiB entry limits. Stores successful list/exists plans only.
- CLI actions run in supervised workers with deadlines and cancellation; an interrupted operation may have already changed state. Direct library execution remains synchronous.
- Regression tests and comparative local microbenchmark.

## Evidence and limits
This is an early implementation, not a certified Skydive replacement. Linux and Windows CI must pass. No interactive Windows desktop, live visual model, browser engine, voice, continuous autonomous planning, or installer is implemented here. See docs/architecture.md, docs/benchmark.md and docs/g1-security.md. The workspace checks are not a hostile-process sandbox; use a dedicated directory and do not share it with untrusted writers. No automatic rollback, concurrent cache writers, or background agent.
