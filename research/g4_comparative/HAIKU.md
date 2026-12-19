# G4 Haiku evaluation

The comparison starts with 38 full-frame development cases previously exercised with Sol and Gemini. It includes 16 generated interfaces, 12 Windows dialog queries, and 10 Windows panel queries. Twenty cases have a target. Eleven require an absent response and seven an ambiguous response. The separate dense Windows fixture covers a render console with toolbar controls, a shot registry, repeated reset controls and icon-only audio monitoring. All proposal formats are review-only.

## Provider availability and interface

The authenticated Kaggle Benchmarks catalog listed claude-haiku-5-5, claude-haiku-4-5-20251001, gpt-6.2-sol and gpt-6-luna. The initial authenticated quota showed USD 9.50 daily and USD 99.50 monthly free allowance remaining. Kaggle automatically ran Gemini 3.8 Flash to validate each task. [Kaggle Benchmarks](https://www.kaggle.com/docs/benchmarks)

The first 38 requests for each Haiku model were rejected by the provider while decoding the image. The SDK default media type is JPEG and the fixture bytes are PNG. The retry explicitly labels the original bytes as PNG. No images were recompressed, cropped, or otherwise changed between the two attempts. The failing runs and their raw errors remain in measurements. [Kaggle SDK image constructor](https://github.com/Kaggle/kaggle-benchmarks/blob/ci/src/kaggle_benchmarks/content_types/images.py)

Anthropic lists Haiku 5.5 for the Messages API computer toolset computer_toolset_20260801 and Haiku 4.5 for computer_20250124 with computer-use-2025-01-24 beta. The newer format places left_click in the tool name and uses toolset_name. The older format carries left_click under input.action. The Kaggle Model Proxy provides OpenAI-style or GenAI-style interfaces. The native-shaped arm elicits those two action formats as text and validates their display-pixel coordinates offline. It does not invoke Anthropic's built-in tool implementation. [Anthropic computer use](https://platform.claude.com/docs/en/agents-and-tools/tool-use/computer-use-tool) [Kaggle Model Proxy implementation](https://github.com/Kaggle/kaggle-benchmarks/blob/ci/src/kaggle_benchmarks/kaggle/model_proxy.py)

| Model | Input per million tokens | Output per million tokens | 5-minute cache write | 1-hour cache write | Cache read |
| --- | ---: | ---: | ---: | ---: | ---: |
| Claude Haiku 5.5, up to 100,000 input tokens | USD 0.10 | USD 0.50 | USD 0.125 | USD 0.20 | USD 0.01 |
| Claude Haiku 5.5, over 100,000 input tokens | USD 0.50 | USD 2.50 | USD 0.625 | USD 1.00 | USD 0.05 |
| Claude Haiku 4.5 | USD 1.00 | USD 5.00 | USD 1.25 | USD 2.00 | USD 0.10 |

Hourly estimates use ordinary Anthropic list prices and observed tokens at 60 requests per hour. These estimates exclude any application execution, cache assumptions, provider-specific discount, or additional tool round trips. Kaggle free allowance consumption is tracked separately. [Anthropic API pricing](https://platform.claude.com/docs/en/about-claude/pricing)

The provider supports streamed response deltas and prompt cache controls. Haiku 5.5's minimum cacheable prefix is 512 tokens. Haiku 4.5's is 4,096 tokens. The Kaggle SDK exposes streamed results and a reasoning setting, while the proxy path does not expose verified Anthropic-native cache-write/read controls for these runs. The client transport tests cover the connection from the benchmark runner to its proxy. Proxy-to-Anthropic connection reuse is outside the observed boundary. [Anthropic streaming](https://platform.claude.com/docs/en/build-with-claude/streaming) [Anthropic caching](https://platform.claude.com/docs/en/build-with-claude/prompt-caching) [Haiku thinking migration](https://platform.claude.com/docs/en/models/haiku-5-5/migration-guide)

## Full-frame comparison

All five models received the same 38 images, prompt and scorer through the corrected PNG submission. Timing includes the request and parsing after the frame is available. The initial media-type rejection is retained separately.

| Model | Correct | Target hits | Absent | Ambiguous | False targets | p50 / p95 / p99 ms | Input / output tokens | USD/hour at 60 requests |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Claude Haiku 5.5 | 24/38 | 20/20 | 1/11 | 3/7 | 1/18 | 1,648 / 2,412 / 3,357 | 40,028 / 8,903 | 0.01335 |
| Claude Haiku 4.5 | 7/38 | 0/20 | 2/11 | 5/7 | 3/18 | 996 / 2,259 / 2,459 | 29,065 / 2,511 | 0.06572 |
| GPT-6.2 Sol | 38/38 | 20/20 | 11/11 | 7/7 | 0/18 | 1,077 / 2,815 / 4,575 | 34,533 / 1,300 | — |
| GPT-6 Luna | 32/38 | 19/20 | 7/11 | 6/7 | 3/18 | 1,408 / 3,797 / 4,825 | 34,533 / 4,940 | — |
| Gemini 3.8 Flash | 33/38 | 20/20 | 9/11 | 4/7 | 1/18 | 3,687 / 6,574 / 11,423 | 46,506 / 13,127 | — |

Haiku 5.5 included the absent label in all eleven raw replies in that class. Ten failed the structured scorer because they set identity to null. One of those replies also appended explanatory prose. Its only valid false target was on an ambiguous request. The table uses the original contract without reparsing rejected replies.

Haiku 4.5 identified some intended controls in text while returning coordinates in the wrong space. For example, it returned [843,230] for a button inside the [825,214,864,251] pixel rectangle of a 960×540 image. The normalized schema mapped that reply to [809,124] outside the target. On the dense action-shape task it frequently put explanations before its object. Both kinds of errors failed the same strict scorer.

## Dense Windows console

| Model | Schema correct | Action-shape correct | Schema false targets | Action-shape false targets | Schema p95 ms | Action-shape p95 ms |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Claude Haiku 5.5 | 10/12 | 12/12 | 0/6 | 0/6 | 1,996 | 2,067 |
| Claude Haiku 4.5 | 1/12 | 1/12 | 0/6 | 1/6 | 2,372 | 4,053 |
| GPT-6.2 Sol | 12/12 | 12/12 | 0/6 | 0/6 | 1,720 | 2,369 |
| GPT-6 Luna | 9/12 | 9/12 | 3/6 | 3/6 | 3,056 | 2,036 |
| Gemini 3.8 Flash | 9/12 | 6/12 | 0/6 | 0/6 | 9,445 | 7,235 |

## Streaming reference

The same four dense-console requests ran with streaming enabled in a separate task. Correctness uses the original schema. GPT streaming responses did not expose token counts through the measured SDK path. Non-streaming token counts are in the full-frame table.

| Model | Correct | TTFT p50 / p95 / p99 ms | Complete response p50 / p95 / p99 ms |
| --- | ---: | ---: | ---: |
| Claude Haiku 5.5 | 4/4 | 995 / 1,421 / 1,421 | 1,310 / 1,555 / 1,555 |
| Claude Haiku 4.5 | 1/4 | 353 / 457 / 457 | 810 / 1,741 / 1,741 |
| GPT-6.2 Sol | 4/4 | 811 / 1,176 / 1,176 | 1,037 / 1,429 / 1,429 |
| GPT-6 Luna | 4/4 | 1,168 / 2,134 / 2,134 | 1,253 / 2,280 / 2,280 |
| Gemini 3.8 Flash | 4/4 | 2,954 / 5,614 / 5,614 | 3,100 / 5,753 / 5,753 |

On a separate four-case dense-panel sample, Haiku 5.5's low-reasoning stream scored 4/4 at 1,589 ms p95 versus 2/4 at 1,868 ms with default reasoning. Haiku 4.5 scored 3/4 at 5,427 ms after the low-reasoning request versus 2/4 at 1,817 ms by default. These runs were small and used a fixed order, so the difference does not establish a general speed or accuracy improvement. The connection-close header arm was retained separately.

None of the compared complete-response p95 results meets the frozen 250 ms perception limit. Development results do not establish the frozen grounding qualification.

## Connection reuse

The SDK version installed in Kaggle was 0.6.3. The first fresh-connection trial used a transport factory found in the current upstream source. That factory was absent in the deployed SDK, so those request errors were retained and excluded from the performance comparison. The retry used a separate public HTTPX client for each fresh-connection request with the same authorized proxy and model settings. The pooled arm used the original client after one recorded warm-up. Each arm used the same four dense screenshots and instructions.

| Model and transport | Correct | TTFT p50 / p95 ms | Complete response p50 / p95 ms |
| --- | ---: | ---: | ---: |
| Haiku 5.5 pooled | 4/4 | 977 / 1,389 | 1,173 / 1,578 |
| Haiku 5.5 fresh | 3/4 | 809 / 1,167 | 1,074 / 1,368 |
| Haiku 4.5 pooled | 0/4 | 300 / 454 | 878 / 2,179 |
| Haiku 4.5 fresh | 1/4 | 303 / 396 | 769 / 2,217 |

Connection reuse showed no consistent improvement on these small samples. Output lengths and correctness changed across requests, and provider-side scheduling was uncontrolled.

## Clarified response contract

The follow-up changed only the instruction. It required a string reason in identity for an abstention and one JSON object without surrounding prose. The scorer was unchanged. The 38 shared image hashes, queries, display sizes and target rectangles matched the first accepted PNG run. The 12 additional cases were the previously evaluated dense console, so this is a matched development rerun.

| Model | Original 38 | Clarified 38 | Target hits | Absent | Ambiguous | False targets | Clarified p50 / p95 / p99 ms | Clarified input / output tokens |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Claude Haiku 5.5 | 24/38 | 37/38 | 20/20 | 11/11 | 6/7 | 1/18 | 1,498 / 2,647 / 3,527 | 41,130 / 8,529 |
| Claude Haiku 4.5 | 7/38 | 11/38 | 0/20 | 5/11 | 6/7 | 3/18 | 1,117 / 1,636 / 1,738 | 29,901 / 2,266 |
| Gemini 3.8 Flash | 33/38 | 36/38 | 20/20 | 10/11 | 6/7 | 1/18 | 3,475 / 14,290 / 23,232 | 47,266 / 17,247 |

On the dense cases, the clarified schema scored 12/12 for Haiku 5.5, 6/12 for Haiku 4.5 and 12/12 for Gemini. The combined Haiku 5.5 result was 49/50, with one false target on an ambiguous request and 2,603 ms p95. Sol and Luna were compared under the identical original prompt. They did not run in this follow-up prompt arm.

The settled Kaggle account counter moved from USD 0.50 to USD 1.45 during the Haiku work, a net USD 0.95 of free allowance. The final daily balance was USD 8.55 and the monthly balance USD 98.55. No money was spent.

## Reproduce

Use haiku_task.py with a destination named for the private task slug, followed by the native-dialog and native-panel capture JSONs. Use --dense with the dense capture JSON created by haiku_dense.py. Use --stream-reference for the four-case TTFT comparison and --fresh-connection for the pooled-versus-fresh client test. The capture script requires OPENDIVE_PHYSICAL_VALIDATION=1 and reads the fixture process's own window. The benchmark task includes image bytes and stays private. Git contains the generator, digest, successful and rejected requests, and score results. Use --legacy-image-metadata to reproduce the rejected request configuration. Use --probe with the dense capture JSON to reproduce the text and image transport probe. Use --clarify-abstention to enable the prompt-only contract diagnostic.

The scorer reports target rectangle hits, absent and ambiguous classification, and false target proposals separately. The p50, p95 and p99 use the nearest-rank percentile. A percentile of a small sample can equal the maximum. TTFT means first nonempty visible chunk received from a streaming response. Synchronous request time has no TTFT measurement. The supported streaming, connection-close and low-reasoning trials use four preselected dense cases, including two present targets, one ambiguous request and one absent request.

The event and visual capture investigation remains separate. The [transient audit](README.md#transient-evidence) uses the prior nine no-timestamp misses and six overlapping-timestamp misses without converting events into pixel observations.
