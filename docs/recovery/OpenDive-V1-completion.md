# OpenDive V1 engineering and qualification campaign

The integration branch incorporates the isolated G4 research and preserves the Workbench redesign, historical failures, and all 74 original G0–G9 requirements. The research branch reached seven successful GitHub workflows. This engineering release keeps the qualification distinction in the frozen contract. See the [requirements matrix](OpenDive-V1-completion-matrix.csv), [Windows setup and attended checklist](../windows-setup.md), and [G4 raw research](../../evidence/g4-architectural-recovery-dev).

## Integrated model choices

The Voice panel selects Gemini 4 Live by default. Credential lookup, microphone consent, session limits and screen-upload controls still apply. The broker selects GPT-6.2 Sol at low reasoning effort with high image detail and structured output when the user enables the default remote perception route. A saved provider profile overrides it. Credentials stay in their existing scoped storage. Standard native/browser, local OCR, tracking, workflow reuse and independent outcomes keep their current execution and permissions. Decision 2 and Flash-Lite remain opt-in experiments. The prescribed Sol profile uses the existing Responses adapter without tools or storage. No paid direct Sol inference was invoked in this campaign. [OpenAI model reference](https://developers.openai.com/api/docs/models/gpt-6.2-sol)

The Workbench supplies a configurable per-task budget of two remote visual attempts by default. The broker enforces it before disclosure and reserves an attempt after consent and before launching a provider worker. The reservation counts failed attempts and approved fallback requests. A limit of zero refuses remote visual attempts. A cache hit still needs its existing fresh approved capture and consumes no remote attempt. The budget is a count, not a pricing guarantee, and does not cover planning or voice. For a CLI broker, set `OPENDIVE_VISION_CALL_LIMIT` from 0 to 100 to enable the same limit.

## G4 development results

The local review path checks the native route first, then obtains one approved capture. WinRT compares recognized words to the request on that frame and returns only match bits and geometry. The inventory ranks exact text evidence before other candidates. A single complete OCR match restricts shape discovery to a native-pixel neighborhood, while full-frame OCR preserves duplicate evidence. Missing, multiple or incomplete matches retain broad geometry review. No transcript leaves OCR or gets stored. No inference, input, or claim of task completion arises from this route. Existing direct remote review remains available where the local observation is insufficient. Existing remote review reuse compares the fresh full-frame digest, query and scope and expires after two seconds. The new pruning is measured for label queries and has no proved icon recall improvement.

| Owned Win32 layout query | OCR matches | Shape pixels | Shape time | Inventory time | Locator time |
| --- | ---: | ---: | ---: | ---: | ---: |
| Duplicate, Inspect | 2 | 308,018 | 7.353 ms | 28.744 ms | 350.840 ms |
| Unique, South lane | 1 | 36,046 | 0.972 ms | 21.890 ms | 346.767 ms |
| Missing | 0 | 308,018 | 8.113 ms | 30.690 ms | 376.502 ms |

All three emitted zero model calls and the independent fixture registered zero clicks. These are separate single case measurements with a common frame size. The shape pass processed 88% fewer pixels in the unique case. The locator still exceeded 250 ms on all three cases. Capture measured 237.669–246.183 ms before the other locator stages. Previous fresh screenshots exposed inadequate bounded review recall. The full model accuracy evidence and 756 ms exhaustive tiled-inventory p95 remain in the G4 research report. Live's historical asynchronous response, stale evidence and scaling failures remain archived.

The DXGI observer's offscreen D3D11 WARP texture readback passed, and the correlator passed four tests. Neither establishes compositor presentation. The existing physical evidence observed all 32 pulses through WGC in an RDC cohort and returned DXGI `DXGI_ERROR_UNSUPPORTED`; prior transient misses remain in evidence. A scoped, foreground physical display session with a supported output is needed to separate missing producer effects from unobserved presentation. The fixture's scored behavior and notification sequence were left intact.

## Operating cost

The existing paired transport tests consumed $0.42 in free Kaggle account inference credits. The previous billing-disabled Google work incurred no personal charge. The strongest measured 32-screen pilot was Sol at 31/32 and 3.013 s p95. It did not meet 250 ms. The structured matched eight-case subset produced 8/8 native and 4/8 resized. Direct Sol API cost per success and a project-specific fallback rate are unmeasured. Kaggle account credits do not identify individual model token costs.

The earlier two verified Flash-Lite fixture actions reported 2,452 input and 130 output tokens across the two accepted calls. At the published $0.30/$2.50 per million rates, that is about $0.00053 per accepted fixture action. At 10, 30 and 60 identical remote successes per hour, the narrow reference is about $0.0053, $0.0159 and $0.0318 hourly. This excludes refusals, retries, voice and planning. The earlier owned local learned workflow completed with zero calls, so its measured provider inference cost was zero. These observations do not provide a representative light, normal or heavy operating budget for production. [Flash-Lite pricing](https://aistudio.google.com/docs/models/gemini-3.5-flash-lite)

## Gate disposition

| Gate | Evidence and remaining requirements |
| --- | --- |
| G0 | Use the exact integration revision's locked Windows and Linux build artifacts and unchanged G0 gate checker. The local release build passed 258 Rust tests with 11 ignored. |
| G1 | Existing adversarial checks remain in CI. Independent sign-off remains externally blocked. Do not count review-mode demonstrations toward independent security approval. |
| G2 | Strict and negotiated identity results remain separate at 27/35 and 35/35. Existing drag, keyboard and hosted routes retained. Diverse interactive native trials, actual mixed-DPI multi-display transitions, and consistent sub-10 ms dispatch remain open. |
| G3 | Existing nested frames, authenticated isolated sessions, tab and navigation verification remain in CI. The scoped fixture is not authorized external website or complete production-tail evidence. |
| G4 | Query-aware review is integrated. Physical compositor evidence, unfamiliar icon recall, general safe grounding and the 250 ms/95% frozen requirements remain open. |
| G5 | Gemini Live runtime and local echo handling are retained. Real speaker/microphone, Telugu-English, barge-in, acoustic timing and voice-driven cross-app gates require the attended campaign. |
| G6 | Typed verified skill training, storage and replay remain available. Unseen broad transfer and frozen training, insertion and scale evidence are pending. |
| G7 | Existing isolated graphs, independently verified dependencies and single-use resumptions remain. Frozen unseen tasks, injected failures and broader unexpected-dialog recovery are pending. |
| G8 | Workbench development tests passed 10/10. The portable ZIP uses an existing Python runtime. Installer lifecycle runs on a disposable Windows host. Signature requires an authorized publisher identity and stability requires the full uninterrupted soak. |
| G9 | Independent development evidence remains available. The frozen paired campaign requires both engineering readiness and actual entitled Skydive access. Zero matched product pairs were recorded. |
| G10 | Prepare setup and limitations internally. Public publication, positioning and discoverability are deferred until applicable qualification is met. G10 is outside the 74 frozen requirements. |

Use the original qualification collector and artifact hashes. Do not substitute development numbers for held-out metrics. The gate checker evaluates evidence completeness at one exact revision. A signed installer, full Skydive comparison and public launch require their own evidence.


## Hosted startup follow-up

The first integration run on Windows verified 10/12 live browser cases. Two cold cases stopped before the browser action completed. One reported a 15-second worker handshake deadline and the other reached the fixture's reply deadline. Linux passed, and the same Windows fixture verified 12/12 locally. The local helper now emits the broker identity handshake before importing Playwright. A development regression executes the embedded source with Python site packages disabled and closes the channel before GO. The action deadline, process containment, origin checks, authorization and fixture seeds remain unchanged. This removes optional dependency loading from the identity handshake. The hosted observations alone do not prove the import caused both timeouts. The installer workflow now triggers when either embedded browser source changes.

The independent native provider workflow repeated the historical strict result at 27/35. All eight refusals reported empty WinForms UIA runtime IDs. The strict errors remain visible and the negotiated path retains its separate result.

The owned loopback navigation comparison verified 150/150 tasks per route with zero outside requests. On local HTTP, overall dispatch p95 was 15.544 ms, navigation dispatch p95 was 18.585 ms and full task p95 was 212.719 ms. The proxy-direct cohort measured 38.648 ms, 43.214 ms and 298.396 ms respectively. Proxy-direct recorded zero Playwright routing-callback time, and its warm navigation dispatch p95 still reached 42.338 ms. The observed proxy tail is inside the navigation path and is not explained by browser startup or routed callbacks alone. The test does not isolate proxy socket or Chromium wait time individually. The proxy stays enabled where its isolation is required.
