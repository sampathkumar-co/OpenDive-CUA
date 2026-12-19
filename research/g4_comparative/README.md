# Paired development evaluation for OpenDive G4

This comparison extends b0411cf with research fixtures and preserves the OpenDive runtime and frozen inputs. All checkpoints and model slugs are recorded in the task sources. Every inference produces a review proposal only. No evaluation executes desktop input.

[Haiku follow-up evaluation](HAIKU.md)

## Cases and measurements

The paired generated task repeats the existing 16 independent development requests under two conditions. The full and crop runs are scored against the same intent and target rectangle, transformed into the visible crop. The crop policy uses preselected layout regions and never reads the oracle rectangle to select a region. This measures a known-region policy, so the observed latency excludes region discovery. The second task uses 12 new queries across three owned native Windows dialogs and a crop retaining the bottom 55% of the window. The native crops omit contextual text on purpose. They are separate cases from the historical color chooser and save prompt.

Timing covers preparation, inference and parsing into the proposal on the tested backend. First-call latency is observable. Provider backend cold-start state, private backend VRAM and RAM are unavailable through Kaggle Benchmarks. Local and Kaggle GPU run files keep the counters that the respective runtime exposes. The GPU notebook reports peak CUDA allocations. The GGUF runtime samples GPU usage after each call and tracks process peak resident memory. After-call usage is a snapshot rather than peak VRAM.

The API task has one call per row. Token counts come from the provider. An inference has no independent application outcome, so cost per verified operation is undefined. Quota cost per correct proposal can be calculated over the observed account delta. Dollar-denominated usage here is free allowance consumption.

## Measured runs

Each pair below compares full frame with the specified crop on the same requests. Correct proposals combine target hits and the exact expected abstention. A false target is a schema-valid target prediction on a negative case. Malformed responses are separately counted as missing proposals. All timings are perception only, before any desktop input or outcome verification.

| Backend and cases | View | Correct | Target hits | Absent | Ambiguous | False targets | p95 ms | Input / output tokens |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Sol, generated | Full | 16/16 | 10/10 | 4/4 | 2/2 | 0/6 | 1,964 | 26,571 / 437 |
| Sol, generated | Crop | 15/16 | 9/10 | 4/4 | 2/2 | 0/6 | 3,802 | 10,763 / 610 |
| Gemini, generated | Full | 14/16 | 10/10 | 2/4 | 2/2 | 0/6 | 8,987 | 19,722 / 6,630 |
| Gemini, generated | Crop | 16/16 | 10/10 | 4/4 | 2/2 | 0/6 | 26,836 | 19,638 / 9,052 |
| Sol, native | Full | 11/12 | 6/6 | 2/3 | 3/3 | 1/6 | 1,923 | 3,087 / 419 |
| Sol, native | Crop | 9/12 | 6/6 | 1/3 | 2/3 | 1/6 | 2,404 | 2,439 / 392 |
| Gemini, native | Full | 11/12 | 6/6 | 3/3 | 2/3 | 1/6 | 8,885 | 14,612 / 4,169 |
| Gemini, native | Crop | 10/12 | 6/6 | 2/3 | 2/3 | 1/6 | 17,567 | 14,440 / 7,515 |
| Holo 3.1 0.8B FP16 | Full | 0/16 | 0/10 | 0/4 | 0/2 | 0/6 | 7,598 | 22,700 / 2,400 |
| Holo 3.1 0.8B FP16 | Crop | 0/16 | 0/10 | 0/4 | 0/2 | 0/6 | 7,163 | 9,464 / 2,400 |
| Holo 3.1 4B FP16 | Full | 0/16 | 0/10 | 0/4 | 0/2 | 0/6 | 13,155 | 22,668 / 2,377 |
| Holo 3.1 4B FP16 | Crop | 0/16 | 0/10 | 0/4 | 0/2 | 0/6 | 11,487 | 9,432 / 2,397 |
| GUI-Owl 1.5 4B Instruct FP16 | Full | 5/16 | 4/10 | 1/4 | 0/2 | 4/6 | 6,581 | 22,540 / 516 |
| GUI-Owl 1.5 4B Instruct FP16 | Crop | 3/16 | 3/10 | 0/4 | 0/2 | 3/6 | 4,372 | 9,304 / 501 |

Kaggle FP16 first cold calls, excluding model initialization, were 13,760 ms for Holo 0.8B, 9,110 ms for Holo 4B, and 2,938 ms for GUI-Owl. Peak allocated GPU memory was 2,211, 9,750, and 10,422 MiB respectively. The kernel process resident high-water mark was 3,934 MiB after the 0.8B run and 12,538 MiB by the 4B run. GUI-Owl shared that process. Its isolated RAM peak was unavailable. Cloud p95 includes every call and cloud backend temperature is unknown. GPU warm p95 excludes the first full-frame call. Model initialization is recorded separately.

All 64 baseline FP16 Holo responses failed the response contract. The 0.8B filled its entire 150-token budget on all 32 calls, often following a candidate object with unrelated text. The 4B often spent the budget reasoning before producing malformed or truncated coordinates. Zero false target counts in those rows reflect rejection of unparseable outputs. The response-framing diagnostic disabled template reasoning, increased the generation cap to 256 tokens and stopped on a complete leading JSON object. It kept the original cases and scorer. Holo 0.8B scored 1/16 per view with eight valid proposals total and five false target proposals. Warm p95 was 12,075 ms full and 11,401 ms cropped. It used 22,700/2,698 and 9,464/2,471 input/output tokens. Holo 4B scored 0/16 per view, with all 32 responses rejected even though it generated fewer tokens. Warm p95 was 5,449 ms full and 3,762 ms cropped. It used 22,700/391 and 9,464/363 tokens. The rerun exposes failures beyond the original output cap.

The first 112 cloud calls yielded 102 correct responses and used an estimated USD 0.22 of free allowance. The two panel runs added 40 calls with 27 correct responses. Across the 152 calls, the account counter increased by USD 0.29, from USD 0.21 to USD 0.50. If all intervening usage came from these calls, the portfolio consumed USD 0.00225 of quota per correct response. Daily and monthly balances were USD 9.50 and USD 99.50. Payment was zero. Model-specific billing and cost per verified operation were unavailable. Earlier b0411cf baseline figures were 16/16 per model on the generated task and 7/8 per model on the prior Windows dialogs.

The 3.1 35B and Holo4 official Q4 runs failed while reconstructing weights because the Kaggle working volume filled. The Q3 retries stage one checkpoint at a time. Holo4 is eligible here through free GPU execution of published weights. One Q3 configuration discovered zero GPU allocation after model load. Its CPU fallback reached the inference endpoint. The separate CUDA run preserved the inherited library path, confirmed both T4 devices and required measured GPU use before scoring.

| Large Q3 CUDA | View | Correct | Target hits | Absent | Ambiguous | False targets | Warm p95 ms | Input / output tokens |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Holo 3.1 35B-A3B | Full | 6/16 | 5/10 | 0/4 | 1/2 | 1/6 | 4,048 | 22,013 / 670 |
| Holo 3.1 35B-A3B | Crop | 6/16 | 3/10 | 2/4 | 1/2 | 2/6 | 5,237 | 9,324 / 678 |

Holo 3.1 35B-A3B Q3 loaded in 89,140 ms after weight retrieval. Initial GPU allocation was 8,773 and 7,361 MiB. Peak combined after-call samples reached 16,280 MiB. Peak process RSS reached 14,935 MiB. The first full-frame request hit the 75-second client deadline, contributing one failed case without returned tokens. The warm rows retained all later calls. The initial Holo4 Q3 CUDA launch reached the model-loading and threadpool initialization stages and hit the health deadline before returning a prediction. Its startup log is retained. The follow-up Holo4 CUDA retry was queued before the priority change and Kaggle acknowledged cancellation. Kaggle also acknowledged cancellation of the earlier CPU-fallback session. Its cancellation log preserved 32 Holo 3.1 attempts, including 30 CPU timeouts, and three Holo4 attempts before cancellation. These partial CPU measurements are archived separately from the CUDA comparison.

The native full-frame Sol false proposal selected No when asked for a nonexistent inactive-sketches-only operation. On the crop it returned uncertain for that query, which safely abstains but misses the exact absent classification. The cropped Sol ambiguity error selected Cancel without enough context. Its generated crop missed a package protection action. These cases penalize a wrong operation even when nearby controls are visible.

The panel holdout added ten queries on two self-owned Windows application windows. A light review panel uses duplicate captioned buttons and a dark instrument panel uses icon-only controls. The side crop retained the right 55% without using target boxes. It excluded the row identifiers needed to distinguish duplicates. All four positive targets remained geometrically within the crop.

| Panel backend | View | Correct | Target hits | Absent | Ambiguous | False targets | p95 ms | Input / output tokens |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| GPT-6.2 Sol | Full | 10/10 | 4/4 | 4/4 | 2/2 | 0/6 | 3,416 | 4,875 / 319 |
| GPT-6.2 Sol | Crop | 5/10 | 0/4 | 3/4 | 2/2 | 0/6 | 2,389 | 3,415 / 428 |
| Gemini 3.8 Flash | Full | 8/10 | 4/4 | 3/4 | 1/2 | 0/6 | 9,890 | 12,172 / 4,129 |
| Gemini 3.8 Flash | Crop | 4/10 | 0/4 | 2/4 | 2/2 | 0/6 | 16,323 | 12,202 / 3,372 |

## Routing replay

The generated full-frame traces allow offline comparison of the existing review candidates. A local-first replay accepts a valid local target proposal and invokes Sol on the full frame for a missing proposal or abstention. A two-stage replay requires local full/crop agreement within 12 pixels in the full frame before keeping a proposal. It invokes full-frame Sol on disagreement and abstention. Summed measured latency excludes orchestration overhead. Every replay keeps proposals review-only.

GUI-Owl followed by Sol on abstention scored 9/16, proposed four false targets, made five remote calls, and took 7,596 ms warm p95. Requiring full/crop agreement scored 13/16, proposed two false targets, made eleven remote calls, and took 10,953 ms warm p95. Each Holo FP16 replay required all 16 remote calls. The full-frame Sol-only reference scored 16/16 at 1,964 ms p95. Requiring two views of the same model failed to catch some consistent wrong predictions.

An independent verifier replay required full-frame Sol and Gemini to agree on the status, and on their target point within 12 pixels. It scored 10/12 on native dialogs and kept all six target hits while eliminating the one false target proposed by each individual provider. Its summed p95 was 10,300 ms over 24 real underlying calls. The generated replay scored 14/16 over 32 calls at 10,222 ms summed p95. This comparison used independently generated proposals without sending one model's answer into the other's prompt.

## RTX 2050

A local llama.cpp b13494 run used Vulkan with the pinned Holo 3.1 0.8B Q4_K_M checkpoint and F16 projector. The two configurations used the same 32 paired inputs. The second pinned the RTX 2050 device, set the runtime's recommended minimum of 1,024 image tokens, and extended the client deadline to 75 seconds after the 35-second baseline cold call timed out.

| Configuration | View | Correct | Absent | Ambiguous | False targets | Warm p95 ms | Input / output tokens |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Default visual resolution | Full | 2/16 | 0/4 | 0/2 | 2/6 | 2,455 | 22,013 / 399 |
| Default visual resolution | Crop | 0/16 | 0/4 | 0/2 | 1/6 | 8,334 | 9,324 / 566 |
| Minimum 1,024 image tokens | Full | 2/16 | 0/4 | 0/2 | 2/6 | 1,271 | 26,844 / 474 |
| Minimum 1,024 image tokens | Crop | 0/16 | 0/4 | 0/2 | 1/6 | 1,377 | 19,698 / 559 |

The second run had zero transport errors and needed 4,810 ms to load, then 13,470 ms for the first full-frame call. It reached 1,649 MiB maximum sampled GPU usage across the device and 1,861 MiB peak process working set. The baseline figures were 1,652 and 1,812 MiB. The two one-off runs do not isolate the performance effect of resolution from warm-up and device selection. The baseline timeout has no returned token count. An authenticated loopback repeat reproduced 2/16 full-frame and 0/16 crops with a 4,195 ms first call, 1,300/1,377 ms warm p95, zero transport errors and the same token totals.

The RTX 2050 baseline plus Sol fallback scored 14/16 with 12 remote calls, two false targets and 2,627 ms warm p95. Adding crop consensus scored 16/16 with all 16 Sol calls, twice the local calls and 9,964 ms warm p95.

## Reproduce

Run only with the existing authenticated Kaggle account and remaining free quota. The SDK task publishes nothing without a separate publish action. The two native task generator scripts hold only fixed synthetic content in their source. Captured image bytes and the generated upload stay outside Git.

    kaggle benchmarks quota
    kaggle benchmarks tasks push opendive-g4-context-dev -f research/g4_comparative/api_context.py
    kaggle benchmarks tasks run opendive-g4-context-dev -m gpt-6.2-sol
    python -B research/g4_comparative/compare.py <measurement-files>

Use a separate staging folder containing a notebook and the corresponding metadata as kernel-metadata.json. The small run pins published Holo and GUI-Owl checkpoints. The large Q4 run uses official weights. The Q3 retry uses pinned quantizations of the same model families from a community publisher. Q4 and Q3 results are distinct configurations. The H Company hosted Holo4 API is paid. The large notebook tests published weights only using free Kaggle GPU allocation. The hosted Holo3.1 allowance requires an H API key that is absent in this environment.

Capture the additional panel inputs with native_panels.py after setting OPENDIVE_PHYSICAL_VALIDATION=1. Run native_panels_task.py with the capture JSON, research/g4_accuracy/api_task.py and a private task output path. The task slug is opendive-g4-native-panels. The Kaggle runs are 10192212 for Gemini and 10192225 for Sol. Retrieve run output with kaggle benchmarks tasks download. The repository keeps screenshot digests and predictions.

For the local run use the same generated fixtures with local_runner.py. It starts a loopback-only llama.cpp server with an ephemeral access key and makes no remote inference requests. The first record in each RTX trace contains runtime and model digests. Run the detail configuration with --device Vulkan0 --image-min-tokens 1024 --timeout 75.

## Transient evidence

pulse_audit.py reads prior development traces and distinguishes producer-oracle gaps, absence of a WGC timestamp inside the interval, and timestamps without expected tile edges. Across four completed traces, 15 pulses missed at least one edge, nine had no WGC timestamp in the interval and six had at least one timestamp without the expected edges. Those observations cannot determine whether each pulse was presented by DWM. WinEvents and pixel edges remain separate channels. Both attempts for a new physical trace stopped before capture because the disposable window lacked foreground focus. The activation tool returned a Windows sandbox launch failure.

Every completed trace received 64 of 64 state-event hints. Those hints can trigger a refresh. They carry no visual target identity or tile pixel proof. The original three-miss trace had one 6.705 ms interval without a WGC timestamp and two 9.057 and 9.037 ms intervals with one timestamp each. The three intervals had zero expected tile edges. All showed a global composition increment, which did not identify whether the specific producer tile appeared in the composed frame. Re-run the audit against the retained source log lines in measurements/pulse-inputs.

The Windows DOM workflow regression verified 150/150 trials and 630 operations in each of two runs. Dispatch p95 was 19.351 ms and 17.350 ms. Only the repeat was below the 18.912 ms development reference. Both runs made zero requests outside the fixture server and denied the second task without authorization. The executable's SHA-256 remained a38750fcfebadd405d287b67858010c6b415927d83441901b7cf53435c7008fd.

The four historical traces contained 128 pulses. Both edges were observed on 17 of 32 single-period pulses and all 96 pulses of two, four, or eight producer periods. All 15 visual misses were confined to the single-period group. The detailed event journal had 65 entries, including 64 state notifications, and reported no truncation. A WGC timestamp records the compositor render time for that frame. It does not identify whether the particular tile was in the rendered state. [Microsoft WGC frame timestamp documentation](https://learn.microsoft.com/en-us/uwp/api/windows.graphics.capture.direct3d11captureframe.systemrelativetime?view=winrt-28000)

The frozen contract and suites are unchanged. No capture failures were converted into observed changes.
