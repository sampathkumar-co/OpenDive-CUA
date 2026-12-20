# OpenDive G4 free and low-cost model evaluation

## Verdict

GPT-6.2 Sol remains the strongest measured direct-grounding reference on the 32-screen Windows pilot. Its 31/32 result is development point accuracy at full resolution. The small cohort, responses above the 250 ms perception limit, and the absence of verified model-driven physical executions leave G4 qualification open. Gemini 4 Live remains useful for review and voice. The local-first hybrid remains the safest execution path available.

## Access, capabilities, and limits

The authenticated Google model catalog admitted Gemini 4 Live, Gemini 3.8 Live, Gemini 3.8 Live Extended Thinking, Gemini 3.1 Flash Live Preview, Gemini 4 Hydrogen, Gemini 4 Helium, Gemini 4 Neon and Gemini Decision 2. The separate exact-ID check returned HTTP 200 for Gemini 2.5 Flash Native Audio Preview 12-2025 with bidirectional generation. The literal Gemini 3 Flash Live model ID returned HTTP 404. The explicitly named 3.1 preview was tested as a separate model. Google documents image input and function calling for supported Live models, background reasoning and nonblocking tools for Extended Thinking, and typed classification for Decision 2. Live Free tier request-count limits can be unset while token throughput is still limited. Decision 2 has a 50,000 input-token-per-minute Free tier limit. [Google rate limits](https://aistudio.google.com/docs/rate-limits) · [Extended Thinking](https://aistudio.google.com/docs/models/gemini-3.8-live-extended-thinking) · [Decisions API](https://aistudio.google.com/docs/decisions-api)

Kaggle admitted GPT-6 Luna, GPT-6.2 Sol, Hydrogen and Neon in its authenticated Benchmarks catalog. It did not list GPT-6.1 Terra, Gemini 4 Helium or Decision 2. No paid OpenAI API was used. The official standard input/output rates per million tokens are $0.10/$0.50 for Luna, $1/$5 for Terra and $2/$10 for Sol. These are OpenAI reference prices, not Kaggle's per-run billing. Google lists Hydrogen Free tier access and $1.50/$7.50 standard paid rates, and lists Neon as paid-only at $3/$15. Neon was tested on Kaggle credits. The reported Gemini Helium Free tier access did not prevent the actual Gemini 4 Helium endpoint from returning a project quota error. [OpenAI model pricing](https://openai.com/api/) · [Hydrogen](https://aistudio.google.com/docs/models/gemini-4-hydrogen) · [Helium](https://aistudio.google.com/docs/models/gemini-helium) · [Neon](https://aistudio.google.com/docs/models/gemini-4-neon) · [Kaggle Benchmarks](https://www.kaggle.com/docs/benchmarks)

## Matched storage and scoring

The archive used its five original layouts, each with two direct trials and two actual candidate-ID trials per compatible generative model. Direct proposals use named normalized bounding-box edges. The candidate arm supplied real locally collected visual markers without oracle coordinates. The models received fresh request or socket context. Repeated layouts are treated as repeats rather than independent examples. Public screenshots supply no live UIA tree, so the matched candidate arm used visible markers alone. UIA and OCR were exercised through the separate local development fixtures. This comparison does not measure the effect of adding live UIA or OCR metadata across models. The Live arm requested a bound tool response. The Kaggle arm used strict text JSON on the same pixels and ground truth because the Kaggle task prompt API had a different output contract.

The 32 full-resolution Kaggle cases used the existing private pilot, same instructions and strict two-coordinate point scorer. The 32 Google Live cases used the same public screenshots resized to the broker and image transfer budgets, and direct named boxes. The pilot table reports whether the predicted center fell inside the expected target. Bounding-box IoU, parse failures, false proposals, correctly handled absent/duplicate cases, response time, and token counts where supplied are kept in the raw evidence. Results across transports do not isolate model effects. A Kaggle prompt could know all the pixels at the hosted resolution, while the corresponding Live screenshot was smaller. [ScreenSpot-Pro source](https://huggingface.co/datasets/likaixin/ScreenSpot-Pro)

## Actual model results

| Model and route | Archive direct | Archive candidate | Public 32-screen pilot | Wall median / p95 | Decision |
| --- | ---: | ---: | ---: | --- | --- |
| GPT-6.2 Sol, Kaggle | 10/10 | 6/10 | 31/32 full resolution | 1.385 / 3.013 s | Best measured public-pilot reference |
| GPT-6 Luna, Kaggle | 10/10 | 4/10 | 24/32 full resolution | 2.297 / 4.855 s | Seven fewer verified points than Sol |
| Gemini 4 Hydrogen, Kaggle | 10/10 | 4/10 | 25/32 full resolution | 6.725 / 29.595 s | Working hosted route, long latency tail |
| Gemini 4 Hydrogen, Google | 0/10 | 0/10 | No score | No accepted proposal | Fourteen timeouts and six HTTP 503 responses |
| Gemini 4 Helium, Google | 5/8 attempted | 1/2 attempted | No score | 2.637 / 24.097 s direct archive | Free project returned HTTP 429 |
| Gemini 4 Neon, Kaggle | 10/10 | 10/10 | Pilot pending | 4.831 / 12.942 s archive | Best archive score, no completed real pilot to rank |
| Gemini 4 Live, Google | 9/10 | 7/10 | 9/32 resized | 3.329 / 5.910 s | Review only |
| Gemini 3.8 Live, Google | 10/10 | 9/10 | 7/32 resized | 4.669 / 16.979 s | Review only |
| Gemini 3.8 Live Extended Thinking, Google | 0/10 | 0/10 | No score | 16.139 / 16.725 s direct archive | No accepted grounding callback |
| Gemini 3.1 Flash Live Preview, Google | 7/10 | 7/10 | 1/32 resized | 5.047 / 10.977 s | Tool and localization failures |
| Gemini 2.5 Flash Native Audio Preview 12-2025, Google | 0/10 | 0/10 | No score | 15.974 / 16.453 s direct archive | No accepted grounding callback |
| Gemini Decision 2, Google | Classification only | 20/20 | 1/32 candidate selection | 1.408 / 3.294 s | Evidence when useful candidates exist |
| Gemini 3.8 Flash, Kaggle task default | 9/10 | 6/10 | Historical run only | 3.426 / 9.875 s archive | Reference transport baseline |
| GPT-6.1 Terra | Unavailable in Kaggle catalog | No score | No score | Unavailable | Paid direct API excluded |

Reported p95 values include failed attempts with elapsed measurements. The public cohorts are pilots and their Wilson intervals describe this sample only. Sol's 31/32 interval is approximately 84.3% to 99.5%. Luna's 24/32 interval is approximately 57.9% to 86.7%. Full per-arm median, p95, counts and recorded usage are in the machine-readable summary.

## Diagnostic and routing results

- The historical 0/20 is unchanged. Bad model frame identifiers, stale persistent messages, and malformed coordinates were demonstrated. In the host-bound archive run, standard Gemini 3.8 Live returned 10/10 direct and 9/10 candidate-assisted. It fell to 7/32 on real Windows screens and 0/8 on fresh public layouts. The better archive scores establish that the historical transport and geometry contracts mattered. They do not explain away real-screen semantic and location failures.
- Extended Thinking received image tokens in the original isolated text/image transport evaluation, but returned no accepted result in 20 trials. In five additionally bracketed text sessions the connection closed. Five independent synthetic-speech/image sessions returned no tool calls despite reported token usage. One reached IDLE while four ended the observation deadline in progress. This is an observed tool/interaction failure for the tested protocols. None of those failures was scored as an independent claim about geometric accuracy. Gemini 2.5 Native Audio also produced no accepted tool response across its 20 trials.
- Vision candidate discovery remains a bottleneck for real interfaces. The prior offline detector found sufficient geometry for 1/32 pilot targets. Decision 2 ranked the existing archive candidates correctly in 20/20 trials and classified three synthetic before/after outcomes correctly. It localized 1/32 pilot targets with the real candidate inventory, identified presence in 17/32, handled the non-ambiguous condition correctly in 29/32, and offered three wrong candidates. Those are classifier measurements and do not score Decision 2 as a coordinate generator or a physical outcome witness.
- A six-screen Gemini 4 Live iteration arm let the model request one bounded crop of the same immutable image, then ran a fresh bound review with host projection. It improved from 2/6 on the matched direct subset to 3/6, with median serial wall time of 6.256 seconds and p95 of 7.583 seconds. No candidate reference boxes were supplied. Neither latency nor accuracy justifies an unconditional crop retry.
- The actual Luna to Decision 2 verifier cascade checked the proposed coordinate using a full view and one native-scale crop. Its fixed pre-evaluation thresholds accepted 22/32 Luna proposals and routed 10 to the existing matched Sol result. It scored 30/32, including two wrong accepted Luna proposals, compared with 31/32 for Sol alone. The estimated median serial wall time was 4.521 seconds and p95 7.692 seconds from measured provider durations. One Decision request received HTTP 429 and fell back. The incomplete cases resumed after the ordinary quota window without replaying the failed inference. This is a review-only measured cascade; any cost savings are conditional on the workload and its quality requirements.
- The owned foreground Windows local hybrid verified one training click, one browser-to-visual replay click on the correct changed row, and zero clicks on the ambiguous run. Browser outcome came from an independent loopback ledger and the Win32 fixture independently counted clicks. Full times were 827.120, 1,916.502, and 488.973 ms. It made zero model calls, zero outside requests and retained zero captured pixels. Six additional hosted Calculator goals verified through independent display readback, with native dispatch p95 of 11.699 ms against the frozen 10 ms requirement. These are execution controls for the study. Model proposals remained review-only and no model-driven physical task was executed.

## Expenditure and open work

Kaggle started at **$9.28 daily and $97.25 monthly remaining** and the last account snapshot showed **$5.10 daily and $93.07 monthly remaining**. The observed draw was **$4.18 in Kaggle inference credits** in each window. This is an account-level measurement and includes the private archive task's automatic Gemini 3.8 Flash arm. The full Neon pilot was submitted to the existing private Windows task. The remote status still showed Running with no start timestamp when checked, the 480-second wait expired, and the log endpoint timed out on repeated reads. It had no recorded predictions in this study and may consume additional credits when the provider starts it. The completed Neon archive run is scored separately. No paid provisioning or duplicate Neon run was attempted.

The Decision verifier used 71,118 reported input tokens across 31 requests. At the published $0.10 per million input tokens, its classifier-only equivalent is about $0.0071 for the cohort, excluding Luna, Sol and execution. Scaling the measured verifier overhead gives about $0.24, $2.37, and $23.71 per 1,000, 10,000, and 100,000 correctly grounded review items, at the observed 30/32 success rate and call mix. This is a paid-rate estimate of the classifier component. The Google project was billing-disabled and no paid fallback or personal payment was used. Kaggle reports account-level inference credits and the prompt logs did not include model-token billing by trial, so a per-model dollar cost, a cost per physical action, and a complete production budget remain unverified. The cascade only reduces inference spend if the cost of Luna plus verification is below the avoided Sol calls. It does not preserve Sol's measured accuracy here. [Decision 2 pricing](https://aistudio.google.com/docs/models/gemini-decision-2)

The fresh Windows cohort selected eight distinct public ScreenSpot-Pro screenshots by a fixed ranking, excluded prior pilot filenames and byte hashes, and retained equal icon and text counts. Gemini 3.8 Live and Gemini 4 Live each scored 0/8. Automatic approval review rejected uploading that cohort to Kaggle because the proposed command would relabel the locally generated dataset metadata before upload. The published upstream card lists MIT. The upload was never executed, and Sol, Luna and Neon have no paired result on these eight screens. The code prepares only the public local evaluation inputs.

No measured free Live configuration solves general G4, and Terra or Helium cannot be ranked as Sol replacements on the available real cohort. Hydrogen's available Kaggle result and Luna's direct result were lower than Sol. Decision 2 is useful for rankings with valid candidates and clean visible outcomes, with high-risk acceptance still unsupported by the measurements. Most routine work can stay local when the existing native and browser routes resolve identity. Available free credits support development review; sustained operation at the required accuracy, latency, and cost is unverified. Full ScreenSpot-Pro, Windows Agent Arena, and frozen qualification were not run. The historical reports and the frozen suite were preserved.

## Reproduction

Use the existing verified Windows executable, the prepared private benchmark data, the Python environment used by the preceding G4 research, and a billing-disabled Gemini project. The tools disclose host observation IDs, never authorize a model action, and retain raw predictions by case.

```powershell
python -B tools/test_free_grounding.py
python -B tools/benchmark_free_grounding.py gemini-3.8-live run.jsonl --repeat 2 --confirmed-free-project
python -B tools/benchmark_free_grounding.py gemini-4-live candidate.jsonl --binary OPENDIVE_EXE --candidates --repeat 2 --confirmed-free-project
python -B tools/benchmark_free_grounding.py gemini-4-live pilot.jsonl --pilot PILOT_DIRECTORY --confirmed-free-project
python -B tools/benchmark_decision_grounding.py OPENDIVE_EXE decision.jsonl --pilot PILOT_DIRECTORY --confirmed-free-project
python -B tools/benchmark_iterative_grounding.py gemini-4-live PILOT_DIRECTORY iterative.jsonl --confirmed-free-project
python -B tools/benchmark_g4_verifier_cascade.py PILOT_DIRECTORY LUNA_PREDICTIONS SOL_PREDICTIONS cascade.jsonl --confirmed-free-project
python -B tools/g4_prepare_fresh_public.py PILOT_MANIFEST FRESH_DIRECTORY
python -B tools/g4_hosted_archive.py OPENDIVE_EXE hosted-archive-task.py
python -B tools/g4_collect_hosted_evidence.py pilot OUTPUT_DIRECTORY gpt-6.2-sol gpt-6-luna
python -B tools/summarize_g4_free_evaluation.py EVIDENCE_DIRECTORY
```

Twenty-six local Python regression tests passed. The benchmark made no changes to the runtime, frozen contract, or historical evidence. Published figures reference development evidence in evidence/g4-free-low-cost-evaluation-dev. The input screenshot sources are linked by revision, filenames and hashes in the manifests. Captured private frames were not published.
