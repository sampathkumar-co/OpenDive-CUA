# OpenDive product preview engineering

This branch integrates the verified compatibility research into the product
runtime. It carries role-neutral native selection, rotation-aware local OCR,
persistent visual observation workers, and incremental visual tracking. The
existing integrated release remains available under its exact source and
executable digest while its soak is running.

## Reference implementation

Microsoft UFO is the closest Windows reference. Its host processing strategy
enumerates desktop applications before choosing an application agent. The
application strategy gathers a scoped UI Automation tree and screenshot,
then merges semantic and visual controls before action selection. Its
application state machine can request additional work after an observation or
action. OpenDive reused the application-scoping pattern and the importance of
observing after effects, while keeping its own Rust broker, exact consent and
postcondition verification. [UFO host strategy](https://github.com/microsoft/UFO/blob/eae3c0a8d168c47cb10df0652e293e092eda1078/ufo/agents/processors/strategies/host_agent_processing_strategy.py) · [UFO application strategy](https://github.com/microsoft/UFO/blob/eae3c0a8d168c47cb10df0652e293e092eda1078/ufo/agents/processors/strategies/app_agent_processing_strategy.py)

Agent S3 delegates the next action to its executor after each observed screen.
The worker maintains bounded visual context and can call reflection. UI-TARS
Desktop runs an iterative screenshot-to-action loop through a pluggable
operator with a loop limit and terminal states. Both are relevant references
for repeated observation. UFO offers the more direct fit for selecting real
Windows applications and grounding semantic controls. [Agent S3](https://github.com/simular-ai/Agent-S/blob/20a80fc5f3988750668ab8689e30086eef879a7e/gui_agents/s3/agents/agent_s.py) · [UI-TARS loop](https://github.com/bytedance/UI-TARS-desktop/blob/3ac2cb8d946d78d5ff92ad17b318eaafa18c178c/packages/ui-tars/sdk/src/GUIAgent.ts)

UFO startup with the existing isolated development interpreter stopped on
missing colorama. The same interpreter lacked pywinauto, OpenAI, MCP and
pydantic. There was no confirmed, authorized free matching Sol endpoint for
an agent run. The paired executable comparison therefore uses the previous
OpenDive release and the product preview. No UFO success or latency number
was fabricated. The OpenDive implementation uses its own source. UFO is MIT and the
Agent S and UI-TARS repositories use Apache 2.0.

## Supported preview workflows

- Choose an already open Windows application by title from the Workbench. The
  native broker enumerates windows only after local consent. A selection
  binds the existing PID, class and exact window title. Reopening or replacing
  the application can require another selection.
- On a supported native selection control, an instruction such as
  select "Security" resolves the label against the approved scope, negotiates
  a real UIA or eligible MSAA provider, asks for exact action approval and
  verifies the resulting selection. Missing or duplicate labels stop.
- On an owned loopback browser page, explicitly ordered instructions with
  then use one disposable Chromium session. Each stage observes the live
  document before selecting one action. Approved operations already completed
  can persist if a later stage stops. OpenDive does not replay a failed or
  uncertain effect.
- Fill a live browser field using an approved workspace text file with
  fill "Receiving note" with the contents of "approved-note.txt". The broker
  reads only the requested file, resolves the unique destination in the current
  document, approves the exact fill and checks the source again before
  dispatch. File contents stay out of model prompts.
- Cloud planning for an explicitly ordered clause uses the existing
  user-configured provider and a fresh, consented browser control inventory.
  The broker accepts at most one validated action for that clause.
- Gemini Live transcripts still enter the same Workbench draft and task
  submission path as text. The draft requires user submission. Existing voice
  settings, provider budgets, verified skills and typed workflow graphs remain
  available.

This is a scoped preview. The new browser continuation covers text fields,
selects, checkboxes and reads on the approved loopback origin. It does not
establish arbitrary application launches, browser accounts, general-purpose
autonomous visual action, unrestricted file operations or skill learning from
every newly introduced continuation. The preview milestone concerns the
declared development and validation tasks. The frozen qualification
requirements and their historical evidence remain separate.


## Measured preview results

| Independently verified positive tasks | Previous release | Preview | Preview median | Preview p95 |
| --- | ---: | ---: | ---: | ---: |
| Browser development | 2/7 | 7/7 | 884.135 ms | 949.865 ms |
| Browser fresh validation | 1/5 | 5/5 | 876.202 ms | 927.921 ms |
| Real Windows settings tabs | 0/5 | 5/5 | 345.195 ms | 375.666 ms |
| Total successful effects | 3/17 | 17/17 | | |

The 21 paired cases include four intentional negative cases. Both releases
stopped correctly on all four. The candidate did not claim task completion in
those cases. The two missing-target cases allowed the independently verified
prefix to persist. Native tab state was read by a separate process.
Controlled browser cases used an independent same-origin fixture event log.
The test driver answered approvals immediately. Task times exclude human review time.
The test driver answered approvals immediately. Task times exclude human review time.
The fresh browser inputs were committed in 1c59893 before their first
evaluation. The subsequent correction scoped inspection consent and made
model-assisted task completion conservative, without tuning any task inputs.

A browser fill approved after a workspace file changed was refused before
dispatch. The browser recorded zero effects. Model-assisted ordered workflows
report their verified actions and request review of the objective. The
measured preview cohort used zero model calls, transferred no provider data,
consumed zero provider tokens, and incurred zero provider cost. Time from
ordered browser runtime entry to the first verified effect had a median of
820.971 ms over the five development tasks on that path and 831.906 ms over
the four fresh tasks on that path. The older release did not emit a comparable
first-effect timestamp.

Physical G4 verification on the final preview located all three expected
rectangles on the moved layout. The first review took 376.714 ms. The two
warm reviews took 94.979 and 91.501 ms. The integrated broker trained a
visual skill in 799.338 ms, then independently verified a moved
workspace-to-browser-to-desktop replay in 1,812.076 ms with zero remote
calls. An ambiguous replay stopped in 476.692 ms with no click.

The observed 17/17 completion clears the 90% target for this declared
preview cohort. These tasks exercise known application boundaries. The result
does not measure broad success on arbitrary unfamiliar software, paid
model-assisted planning, authenticated public websites, or attended physical
voice control. No competitive or frozen qualification claim follows.

## Reproducible evidence

Run the following with a Windows interpreter that already has Playwright
and Chromium available. The test probes operate only on disposable files,
the owned Internet Options dialog, and loopback browser forms.

~~~powershell
python -B tools/product_ordered_browser.py integrated.exe opendive.exe research/product-preview/browser-development.json development.jsonl
python -B tools/product_ordered_browser.py integrated.exe opendive.exe research/product-preview/browser-validation.json fresh.jsonl
$env:OPENDIVE_PHYSICAL_VALIDATION='1'
python -B tools/product_native_selection.py integrated.exe opendive.exe native.jsonl
python -B tools/product_source_freshness.py opendive.exe source-freshness.json
python -B tools/test_operator_app.py opendive.exe workbench
~~~

The raw evidence preserves failures from the initial runner attempts. The
first lacked a pre-created skill cache. The next exposed a fixture-only MIME
restriction on the prior loopback HTTP route. The measured comparison used
equivalent page markup on both releases. The new continuation uses the
existing isolated Playwright session. The earlier integrated release remains
available and its in-progress soak remains attached to its original digest.

Stand-alone formal follow-up still includes independent G1 review, the
frozen native and visual campaigns, physical voice validation, eight-hour
soak completion, signing and controlled matched competitive evidence.


## Windows distribution

The tested product source is eb07ebad85646efefe7420da4cebdfe4d4fa15c5. The
hosted Windows installer passed install, upgrade and uninstall. The local
check recorded its Authenticode status as NotSigned. All eight hosted workflows passed on the exact source revision. The hosted package
manifest and content hashes matched the exact source revision. The portable
packaging is usable separately from the existing release. Browser tasks need
the configured trusted Python interpreter, Playwright, and Chromium.

[Hosted Windows package and lifecycle test](https://github.com/sampathkumar-co/OpenDive-CUA/actions/runs/50638869871)

Use the artifact checksum list to distinguish the local development build
from the independently compiled hosted executable. Package and benchmark
evidence belong to their respective build IDs. The original integrated
branch stayed at 2a9f76d while its exact executable continued to soak.
