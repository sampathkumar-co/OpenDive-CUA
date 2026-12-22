# OpenDive

OpenDive is a Windows-first computer-use assistant. Its Rust broker runs scoped filesystem, native desktop and browser actions. The Workbench shows approvals, progress and independent verification results. It can reuse learned workflows, observe Windows applications locally and ask a configured vision model to propose a target when a local route cannot identify it.

## Run on Windows

Use a trusted 64-bit Python environment with Tk. Extract the portable package and run this command from the extracted directory. The unsigned installer can create Start menu shortcuts using the same Python environment.

```powershell
python operator_app.py opendive.exe
```

Browser workflows also need the Playwright and Chromium installations associated with that Python. Gemini Live voice needs `websockets==15.0.1`. The packages use the runtime you select and do not install those dependencies automatically. On the first run, choose a dedicated test workspace. Try a read-only task such as “Check if notes.txt exists” and review what the broker asks to access.

## Models and permissions

Workflows start with local capabilities and stored skills. Enable cloud planning only for tasks that need it. Gemini 4 Live is the default selection in the Voice panel. Connecting requires a Gemini credential and session consent. Runtime voice controls govern microphone input and any approved screen transmission.

GPT-6.2 Sol is the default remote grounding profile. Remote grounding requires a configured credential, permission to use the remote route, and review of the exact screenshot transfer. The Workbench defaults to two remote visual attempts per task. Set the limit to zero to prevent visual inference uploads from that broker, or use a different limit and provider profile in **Models & privacy**. OpenAI, Anthropic, Gemini and compatible endpoints remain configurable. The visual limit counts attempted requests, including an authorized fallback. It does not meter planning or voice usage. Store keys in Windows Credential Manager.

Visual predictions are proposals. The broker validates the target against the approved frame, checks freshness before input, and verifies the outcome independently. Use the emergency stop in the Workbench or press Escape. If an effect was already attempted, interruption does not imply rollback or permission to replay it. See [session permissions](docs/session-permissions.md).

## Build from source

```powershell
cargo build --release --all-features --locked --offline
cargo test --all-targets --all-features --locked --offline
```

Windows builds use x64 MSVC and the installed Windows SDK. Populate the locked Cargo dependency cache before running the offline commands. Use [the Windows packaging guide](docs/windows-setup.md) to build and verify a portable package or installer.

## Status

This is an unsigned engineering release. Native and browser fixtures verify specific actions and workflows. General visual grounding, attended voice, production readiness and competitive performance depend on separate qualification evidence. Review the [completion report](docs/recovery/OpenDive-V1-completion.md), [frozen contract](gates/contract-v1.json), and [G4 research evidence](docs/recovery/G4-architectural-recovery.md) before interpreting development results.


Workbench enables **Review plan once** for eligible workspace tasks and single-document browser or single-window native objectives. Clear it for strict confirmation. Supervised integrations can continue to set the objective confirmation mode explicitly. Frames without a mode selection for confirmation retain strict confirmation.

Plain CLI approvals require an interactive terminal. For a deliberately supervised legacy integration whose controller owns the input pipe, set `OPENDIVE_SUPERVISED_STDIN=1` only for that OpenDive child process. Workbench uses its existing session-bound operator protocol.
