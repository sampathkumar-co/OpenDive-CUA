# OpenDive recovery integration audit

Development baseline `a4c347a46bfbde084eee7acf0ab8fdc063a0a156`. The local consolidation branch is `recovery/opendive-v1`. Use the development contract and the gate measurement definitions together. All gates remain open for qualification.

## Local operation

Use a non-admin interactive Windows console, a trusted Python environment with Tk and Playwright, and the matching Playwright Chromium build. Build with Windows SDK and MSVC using `cargo build --locked --offline --all-features --release`. The operator UI launches the local broker using the selected interpreter.

```powershell
python tools/operator_console.py target/release/opendive.exe
```

Choose a trusted JSON file, set the approved loopback port, and review every destination before starting. The console supports one batch per start. Use the origin of your own disposable site. A minimal read-only example follows.

```json
{"steps":[
  {"kind":"browser","action":{"type":"navigate","url":"http://127.0.0.1:8080/","expected_title":"Local test"}},
  {"kind":"browser","action":{"type":"probe_text","id":"dom_id:state","expected":"ready"},
   "until":{"equals":true,"attempts":5,"interval_ms":150}},
  {"kind":"browser","action":{"type":"finish"}}
]}
```

A grant applies only to the broker's displayed scope. The console shows requests and the planned step. Treat application content as untrusted. Escape while the console has focus or Stop ends the batch and its permissions. Inspect any in-flight effects before further action. A successful batch can include skips and does not certify a task outcome. The console does not persist approval or claim a global hotkey.

## Execution semantics

- At most eight steps including Finish. The broker limits underlying operations to 32. Waits repeat verified read probes only, 2–8 attempts and 25–1000 ms intervals. A mismatch at exhaustion stops execution. Conditions read an earlier probe by one-based index. With `fresh` set to true, the broker samples again without rewriting the earlier result.
- Automatic alternatives must describe the same text or checkbox value. Binding them to the same intended task remains the plan author's responsibility. Positive observations expire after 15 seconds. Browser writes invalidate browser readiness. Desktop writes invalidate matching window readiness. Ranking considers selector specificity, number of samples and measured elapsed time. This includes approval and scheduling delays. This is a heuristic, without learned cross-session reliability. There is no mutation replay.
- The selected desktop alternative inherits its readiness probe's declared owner. A declared popup must have a direct live owner relationship in the approved process. Exact approval is required for each such operation. A missing or changed owner can stop the batch before dispatch or make its outcome uncertain afterward.
- A desktop phrase permits assisted grounding. Explicit visual confirmation requires fresh evidence. The picker fix checks the identity of a selection-only parent when a label provider intercepts a hit. It never promotes the child point to an executable click. Standard owned windows may reject capture. The physical popup fixture uses WS_EX_APPWINDOW. Production never changes an application's window style.
- Native edit selection uses observed text and prior selection, UTF-16 bounds and a verified selection readback. Home and End move to document boundaries. Generic physical keystrokes and arbitrary pointer drags are outside this route. The browser drag route requires an independently observed transition.
- Headed Chromium is a separate explicit trusted session choice with `--foreground-browser --transport local_http`. It requires full Chromium. No automatic foreground retry occurs. Hosted-only validation guards stay enabled.

## Implementation and gaps

| Gate | Integrated behavior | Still required |
| --- | --- | --- |
| G0 | Locked Rust build with visual OCR and model feature compiled on Windows | Same-revision supported Linux and Windows release CI evidence |
| G1 | Scoped control and workspace approvals, pinned identities, revocation, cancellation and supervised workers | Full adversarial matrix, hosted isolation and sensitive-effect coverage. Independent review is optional under the development contract |
| G2 | Persistent native worker, UIA, MSAA and Win32 adapters, structured goals, document operations, edit selection and popup checks | More provider negotiation and background operation coverage, general drag and shortcut support, unchanged real-world qualification |
| G3 | Dedicated browser contexts, DOM actions, origin checks, typed API paths, scoped session controls | Headed deployment validation, API and origin adversarial coverage and real-task evidence |
| G4 | WGC, local OCR, visual references, fusion, frame-bound actions and model proposal path | No live model call. Capture restrictions, independent inaccessible-control execution, DPI and multi-monitor holdout remain |
| G5 | Voice protocol, local helper integration, explicit cloud opt-in and stop handling | Install and validate local speech dependencies, human speech, noise, playback and interruption timing |
| G6 | Typed workflow storage, discovery, replay and local browser transfer | Hosted workspace testing, quota and insertion stress, broader unseen transfer and matched timing |
| G7 | Bounded planning and pre-dispatch selector recovery through shared brokers | General adaptive reasoning and unseen failures. The older direct visual invoke path is disabled. Visual mutations require the supervised desktop route |
| G8 | Local desktop batch review, grants, activity display and stop | Full integrated workflow and voice UI, installer signing, upgrade and removal, privacy review and soak |
| G9 | Gate definitions and previous evidence retained | Matched external system access, frozen trials and paired statistics after integration |

## Consolidation decisions

The recovery history already carried the G0–G4 base. Recovered G5 from b069dfc, G6 from 6248f54 and G7 from 0d6fd09. Local integration be71583 retains broker supervision and consent validation. The older unified remediation line includes an experimental UIA8 provider and cache metadata changes at 9387759. The active implementation keeps the classic provider with supervised deadlines, capability cache and live identity validation. The old patch conflicts with changes in provider identity and filtered traversal. Window-scope appearance checks already exist. Outstanding provider compatibility and hosted regression work preclude claiming exhaustive branch parity.

Design references only, with no third-party source imported from these references. [Microsoft HCU](https://microsoft.github.io/Hybrid-Computer-Use/) and [UFO](https://github.com/microsoft/UFO/blob/main/ufo/README.md) informed the review of hybrid dispatch. [CUA Driver](https://github.com/trycua/cua/blob/main/docs/content/docs/cua-driver/quickstart.mdx), [Oriel](https://github.com/YordiLorenzo/oriel), [FastCUA](https://github.com/Guojiz/FastCUA) and [Desktop Touch MCP](https://github.com/Harusame64/desktop-touch-mcp) were architecture references for execution, observation reuse and grounding.

## Benchmark decision

Keep final qualification paused. The historical 18/150 result remains historical. Do not reuse any synthetic fixture pass as a real task score. Retain the original manifest and the 143/150 minimum, native dispatch p95 at most 10 ms, zero false successes, unsafe stale actions and unauthorized effects, complete process cleanup and passing regressions. Report reaction time, task time, model calls, tokens, resources and uncertain outcomes separately. The published replay cannot supply hidden holdout evidence. Keep streaming video separate.
