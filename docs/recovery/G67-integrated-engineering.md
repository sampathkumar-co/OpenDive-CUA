# Integrated G6 and G7 development evidence

Baseline: `438ee38054fc114953563a52b8393ce89f73eac8` on `recovery/opendive-v1`. This report covers functional development. The frozen contract and qualification evidence are separate.

## Runtime

Run `opendive adaptive --workflow WORKSPACE CACHE REQUEST [--cloud]`. The cache and workspace must be separate, existing directories. A request supplies an intent, allowed scopes and two to four explicit ordered stages. Each stage must finish verification before the next stage begins. The coordinator stops on refusal, cancellation, failed verification or unresolved grounding. Earlier effects may persist. The coordinator never resumes or replays an uncertain mutation.

For example, the following request checks a fresh workspace name, then transfers an approved single-line source to a uniquely observed form field. Replace the loopback address, title and interpreter with those of your disposable fixture.

```json
{
  "intent": "Check the note and enter it into the local form",
  "filesystem": {"label": "Selected workspace"},
  "browser": {
    "label": "Local form",
    "origin": "http://127.0.0.1:8000",
    "url": "http://127.0.0.1:8000/form",
    "expected_title": "Local form",
    "python": "C:/path/to/python.exe"
  },
  "stages": [
    {"kind": "intent", "route": "filesystem", "intent": "Check if note.txt exists"},
    {"kind": "transfer", "source": "note.txt", "selector": "dom_id:editor"}
  ]
}
```

Intent stages also accept the selected browser and Windows desktop routes. For example, an exact observed control can be addressed with `fill "Customer reference" with "Record 42"`. Browser actions are limited to supported semantic reads and field, checkbox and selection operations. Desktop intent edits and toggles through the existing verified worker. Each stage independently observes its scope. Browser state is retained inside one stage and its disposable context closes at the end. A `locate` stage with a `query` uses the selected Windows window, looks for a unique semantic match and uses local OCR on semantic miss. It yields a proposal for review. A visual observation never grants input authority.

Set `"learn":true` to request separate storage consent after a verified intent stage. Filesystem, browser and native recipes contain operations, scoped provenance and parameter slots. Current values, selectors and observations are reconstructed from fresh evidence and remain out of the skill records. A changed binding still requires current authorization. Scope binds a browser recipe to workspace identity and loopback origin, and binds a native recipe to workspace identity and window metadata. The live workers separately check document or process identity. These namespaces do not authenticate an application across process or server restarts.

The transfer rechecks the source after exact fill approval and before dispatch. Its output is a verified field edit in a disposable context. There is no server submission or durable save assertion. The workflow reports verified stages. The runtime leaves original-goal completion and persistence unset.

With `--cloud`, an unresolved free-form intent can use the configured planning model. An exact control request that resolves to an absent, ambiguous or incompatible target stops. Omitting explicit stages with `--cloud` uses the existing separately consented decomposition path. Model-generated stages use only offered filesystem, browser and desktop intent routes. Transfer and locate stages require explicit caller selection.

Set `OPENDIVE_PLANNING_ENDPOINT` to an exact Chat Completions-compatible URL and `OPENDIVE_MODEL` to the model served there. HTTPS can use a separate `OPENDIVE_PLANNING_API_KEY`. Plain HTTP is limited to literal loopback and carries no credential. The consent prompt names the custom endpoint and model. Requests use bounded responses, no proxy discovery and no redirects. With no custom endpoint, existing OpenAI planning settings remain compatible. Visual model settings and the reviewed G4 acceptance path remain owned by the existing foreground desktop broker. Successful planning responses report body bytes, elapsed time and provider-reported tokens. Cost remains unknown when the runtime has no billing data.

## Requirements matrix

| Capability | Engineering status | Evidence and limits |
|---|---|---|
| G6 typed filesystem and browser intent reuse | Integrated | Fresh grounding, scoped structure lookup, readback, explicit storage consent and a real Chromium mutation oracle. The development runner uses changed directory names, form labels and values. |
| G6 Windows native intent reuse | Integrated through the existing scoped UIA worker | The adaptive path revalidates current values and respects the caller's skill setting. New cross-route native training has no physical evidence in this campaign. G2 provider negotiation and unsupported strict UIA capabilities remain separately tracked. |
| G6 bounded storage and privacy | Existing store reused | Record caps, quota reservation, eviction and checksum validation remain in place. The integrated test inspects actual cache records for training data leakage. |
| G6 visual skill learning | Open | The workflow integrates visual observation. Durable replay of pixel-grounded effects requires a typed postcondition and independently verified training evidence. Review-only candidates carry no execution or learning authority. |
| G7 local ordering and data transfer | Integrated | Stage-by-stage verification, exact scope and action approvals, failed-stage boundaries and one explicit file-to-browser transfer. The browser fixture independently records every field mutation. |
| G7 model selection and telemetry | Integrated for compatible endpoints | Loopback protocol fixture tests transmission, declined transmission, response validation, token/body metrics and no credential on loopback. Its responses are scripted for protocol testing. No model accuracy or hosted-provider availability claim. |
| G7 broader task context and recovery | Bounded | Current stages are sequential. Existing typed routes retain bounded pre-dispatch recovery. Arbitrary dependency graphs, durable task resumption and coordinated authenticated browser state across stages remain open. |
| G7 G4 integration | Observation-only within workflow | Execution of reviewed model proposals stays in the dedicated foreground broker with its independent witness. No physical G4 run on this revision. |
| G4 capture | Outstanding physical limitations | The previous RDC WGC run observed 32/32 pulses. A later console run observed 30/32. DXGI duplication was unsupported in the tested session, leaving independent compositor presentation unverified. See [G2–G4 engineering](G234-functional-engineering.md). |
| Formal G6/G7 qualification | Open | Frozen evidence and dependency qualifications are still required. This campaign does not establish equivalent cold/warm model savings, the required held-out population, or formal recovery rates. |

## Reproduction

```powershell
cargo build --release --locked --offline --all-features --target x86_64-pc-windows-msvc
cargo test --lib --locked --offline --all-features --target x86_64-pc-windows-msvc
python -B tools/g7/integrated_workflow.py target/x86_64-pc-windows-msvc/release/opendive.exe g67-evidence --windows-fixture-acl
```

Use an interpreter with the existing Playwright runtime and Chromium. The Windows fixture flag grants read-only ACL entries within the generated disposable directory so the existing reduced token can read its inputs. The regression preserves individual traces and the independent form-event results.
