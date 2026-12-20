# OpenDive workbench and bounded workflows

Source baseline `a59ba4c69c7fc54e789d9746f644b1019457658c` on `recovery/opendive-v1`. This work adds development evidence. Frozen qualification is tracked by the existing contract.

## Production entry points

Launch `python tools/operator_app.py path/to/opendive.exe`. The Task tab runs a natural instruction against the selected workspace, exact loopback page, or selected native window. The operator can also open an adaptive workflow request or use the existing local batch console. Runtime consent carries a request ID. An earlier response, a mismatched response or a runtime event cannot approve the next operation.

The workbench exposes timing, applied route, verification events and available model counters from the broker. It uses Windows Credential Manager for BYOK, keeps screenshot uploads disabled by default and can save a bounded history containing only timestamps, timing, exit and verification metadata. Pause holds the next review and an in-flight action can finish. Cancel uses a Windows event, and emergency stop additionally terminates the broker. Review dialogs and consent do not revoke effects already dispatched. For capture and visual clicks, the workbench minimizes after approval and gives the operator time to return to the selected window. The broker still verifies foreground, process and frame identity before proceeding.

Set model fields for the supported planning gateway or the existing local and remote vision interfaces. The app never stores API keys in profile JSON. Local vision needs a supported model already present in the selected Python environment. Separate consent covers each remote transmission. Costs and tokens depend on provider evidence.

## Adaptive graph

Supply `graph` instead of `stages` to `adaptive --workflow WORKSPACE CACHE REQUEST [--cloud]`. Graphs contain one to eight uniquely named nodes, each with up to four explicit dependencies. The broker checks the entire graph before any action and runs ready nodes deterministically. `when` can reference the Boolean result of an unconditional browser `probe_text` named in that node's dependencies. A false branch is skipped, and a downstream node whose required dependency was skipped is also skipped. Refusal, uncertain effect and cancellation end the run.

```json
{
  "id": "member",
  "depends_on": ["membership"],
  "when": {"probe": "membership", "equals": true},
  "step": {"kind": "browser", "action": {"type": "read", "id": "dom_id:status", "expected": "Member"}}
}
```

Typed `browser` and `file_to_browser` nodes use one disposable browser context for the graph. Browser document, tab and same-origin checks run for each action. Each graph receives a new context and no cookie export. File transfer observes an eligible field and rechecks source text after exact fill consent. Ordinary intent stages still use their existing independently scoped workers.

A `visual_click` graph node specifies a query, a distinct visible outcome witness, and the local or remote provider. The runtime discovers the exact scoped window, captures a fresh frame, obtains a proposal, obtains explicit frame/target and action approvals, and uses the production G4 acceptance verifier. Storage requires a verified input and independent visible witness followed by separate consent. The stored record is scoped to the selected workspace and window class/title namespace and contains only the operation and query/witness slot names. `require_skill` requires a live, scope-matching record. Replay binds current parameters and obtains fresh perception, consent and readback. No screenshot, coordinate, credential, prompt or prior approval is stored.

## Requirements matrix

| Requirement | Status and evidence |
|---|---|
| G6 durable typed visual click recipe | Integrated with the shared G4 proof boundary. A successful live visual skill training and transplant still needs model, foreground and independent witness evidence on the target. |
| G7 typed dependencies and conditions | Integrated. Cycle, outside-origin and invalid-condition cases fail before dispatch. |
| G7 authenticated browser continuity | Integrated for explicit browser graph nodes using one isolated loopback context. The independent server fixture checks cookie presence and a new guest context. |
| G7 conditional data transfer and recovery | Typed source-to-browser transfer and verified Boolean predicates. Existing route-specific pre-dispatch recovery remains bounded. Durable resumption and arbitrary data values are outside this graph contract. |
| G8 workbench | Uses production natural plans, stage graphs, approvals, provider config, Windows credentials and read/delete library commands. Pause takes effect at the next consent boundary. |
| G8 installer | Uses the existing per-user AppId for upgrade. Choose an existing trusted Python runtime with Tk and pythonw. Playwright, Chromium and local inference dependencies stay separate. |
| G8 signing | The build accepts an external named signing command and verifies Authenticode for signed output. A development installer is unsigned when there is no signing identity. |
| Physical G4, signed distribution and frozen qualification | Open. Existing capture gaps carry forward. Formal soak and competitive testing are outside this development campaign. |

## Installer build

Prepare and verify the ZIP with `tools/package_windows.py` and extract it into a staging directory. Run `tools/windows-installer/build.ps1 -Compiler PATH-TO-ISCC -Stage STAGE -Output OUTPUT`. Authorized signed builds can supply `-SigningCommand` with the Inno Setup quoted file placeholder `$f` and their legitimate signing identity. Sign the runtime before assembling the manifest if publisher signing also covers the runtime. [Inno Setup SignTool reference](https://jrsoftware.org/inno-setup/documentation/topic_setup_signtool.htm)

The installer does not start OpenDive or download dependencies. The Start menu uses the selected runtime's windowed launcher. Install and upgrade preserve user-created app data, and removal is available within the app for saved credentials and history. The hosted lifecycle test checks install, upgrade and uninstall within a disposable runner.
