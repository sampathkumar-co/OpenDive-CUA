# OpenDive

Project website: [OpenDive](https://opendive-project-site.vercel.app/).

OpenDive is a Windows-first computer-use assistant. Its Rust broker runs scoped filesystem, native desktop and browser actions. The Workbench shows approvals, progress and independent verification results. It can reuse learned workflows, observe Windows applications locally and ask a configured vision model to propose a target when a local route cannot identify it.

## Run on Windows

Use a trusted 64-bit Python environment with Tk. Extract the portable package and run this command from the extracted directory. The unsigned installer can create Start menu shortcuts using the same Python environment.

```powershell
python operator_app.py opendive.exe
```

Browser workflows also need the Playwright and Chromium installations associated with that Python. Gemini Live voice needs nothing else. The packages use the runtime you select and do not install the browser dependencies automatically. On the first run, choose a dedicated test workspace. Try a read-only task such as “Check if notes.txt exists” and review what the broker asks to access.

## Models and permissions

Workflows start with local capabilities and stored skills. Enable cloud planning only for tasks that need it. Gemini 4 Live is the default selection in the Voice panel. Connecting requires a Gemini credential and session consent. Runtime voice controls govern microphone input and any approved screen transmission.

GPT-6.2 Sol is the default remote grounding profile. Remote grounding requires a configured credential, permission to use the remote route, and review of the exact screenshot transfer. The Workbench defaults to two remote visual attempts per task. Set the limit to zero to prevent visual inference uploads from that broker, or use a different limit and provider profile in **Models & privacy**. OpenAI, Anthropic, Gemini and compatible endpoints remain configurable. The visual limit counts attempted requests, including an authorized fallback. It does not meter planning or voice usage. Store keys in Windows Credential Manager.

Visual predictions are proposals. The broker validates the target against the approved frame, checks freshness before input, and verifies the outcome independently. Use the emergency stop in the Workbench or press Escape. If an effect was already attempted, interruption does not imply rollback or permission to replay it. See [session permissions](docs/session-permissions.md).

**Live mode (experimental)** is for working while you watch: it looks, does one to three things, looks again, and follows spoken or typed corrections. See [Live mode](docs/live-mode.md).

**One-brain try-out (research)** is a separate experiment in [`one_brain`](one_brain/results.md) where one model sees the screen and chooses each step. With Gemini 4 Live it passed 5 of 10 practice tasks, so it is not ready for real accounts or files.

## Build from source

```powershell
cargo build --release --all-features --locked --offline
cargo test --all-targets --all-features --locked --offline
```

Windows builds use x64 MSVC and the installed Windows SDK. Populate the locked Cargo dependency cache before running the offline commands. Use [the Windows packaging guide](docs/windows-setup.md) to build and verify a portable package or installer.

## Status

This is an unsigned engineering release. Native and browser fixtures verify specific actions and workflows. General visual grounding, attended voice, production readiness and competitive performance depend on separate qualification evidence. Review the [completion report](docs/recovery/OpenDive-V1-completion.md), [frozen contract](gates/contract-v1.json), and [G4 research evidence](docs/recovery/G4-architectural-recovery.md) before interpreting development results.


Workbench asks **Only when it matters** by default: once for the objective and its scopes, then before a press, before any change on a public website, and whenever the request is unclear. Choose **Once for each plan** or **For every step** for closer control. Requests that name no confirmation mode keep strict confirmation. See [how an objective runs](docs/objective-lifecycle.md).

A workspace, a page on this computer, a public `https://` site and a Windows application can be combined in one task. Public sites open in an anonymous session that never signs in.

Plain CLI approvals require an interactive terminal. For a deliberately supervised legacy integration whose controller owns the input pipe, set `OPENDIVE_SUPERVISED_STDIN=1` only for that OpenDive child process. Workbench uses its existing session-bound operator protocol.
