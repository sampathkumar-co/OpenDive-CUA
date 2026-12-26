# Track 3: model and transport latency (2026-12-26)

**Evidence tags.** [P] page or source read directly. [X] official page seen only as a search extract: this session blocks `openai.com`, `developers.openai.com` and `ai.google.dev`. [T] third-party page, also extract only. No paid API calls were made; nothing here was timed on OpenDive.

**Answer.** Use the accessibility tree plus a small typed-choice model for most steps, and a streamed vision model only when that fails. Estimated step: 0.25-0.4 s, against about 6 s before today's first action.

## Today (read from source)
- `planner.rs` sets no reasoning effort, so the model's default applies. It waits for the full JSON plan.
- `Agent::timeout(30s)` covers the whole request, body included (ureq 2.12.1 `src/agent.rs` [P]), so it would also cut off a long stream.
- `main.rs` asks y/N before **every** action. In a loop, that human wait would exceed every figure below.
- `engine.rs` has no click or type action. `desktop.rs` only lists top-level windows, starting PowerShell each time.

## APIs
| | OpenAI | Anthropic | Google |
|---|---|---|---|
| Computer use | GPT-6.1 Sol [X](https://developers.openai.com/api/docs/models/gpt-6.1-sol), GPT-6 Luna [X](https://developers.openai.com/api/docs/models/gpt-6-luna) | Toolset, including Haiku 5.5 [P](https://platform.claude.com/docs/en/agents-and-tools/tool-use/computer-use-tool) | Gemini 4 family, 3.8 Flash [X](https://ai.google.dev/gemini-api/docs/computer-use) |
| Several actions per turn | Yes [X](https://developers.openai.com/api/docs/guides/tools-computer-use) | Yes [P](https://platform.claude.com/docs/en/agents-and-tools/tool-use/computer-use-tool#batch-actions) | Not verified |
| Streamed actions | Completed items can run early ("eager") [X](https://developers.openai.com/api/docs/guides/tools-computer-use-sdk-drivers) | Partial JSON on user-defined tools [P](https://platform.claude.com/docs/en/agents-and-tools/tool-use/fine-grained-tool-streaming) | Not verified |
| Persistent state | WebSocket, 60 min, sends only new items [X](https://developers.openai.com/api/docs/guides/websocket-mode) | HTTP message threads, beta [P](https://platform.claude.com/docs/en/build-with-claude/message-threads) | Live API [X](https://ai.google.dev/gemini-api/docs/live-api/capabilities) |
| Live video | GPT-Live-1.2, $0.07/min; delegates up to 8 sampled frames [X](https://developers.openai.com/api/docs/guides/live-delegation) | None found | At most 1 frame/s [X](https://ai.google.dev/gemini-api/docs/live-api/capabilities) |
| Input/output, $/M tokens | Luna 0.10/0.50; 6.2 Sol 2/10 [X](https://developers.openai.com/api/docs/pricing) | Haiku 5.5 0.10/0.50 (prompts up to 100K); Sonnet 5.6 2/10 [P](https://platform.claude.com/docs/en/about-claude/pricing) | Hydrogen 1.50/7.50 [X](https://blog.google/innovation-and-ai/models-and-research/gemini-models/introducing-gemini-4-hydrogen/) |
| Speed tier | Fast 2x price; Ultrafast on some Sol/Astra models [X](https://developers.openai.com/api/docs/guides/fast-mode) | Fast mode raises tokens/s, not first-token time [P](https://platform.claude.com/docs/en/build-with-claude/fast-mode) | Priority tier [X](https://ai.google.dev/gemini-api/docs/pricing) |

I found no Skydive API. OpenAI's **Decisions API** (GPT-6 Luna) takes text, images or JSON and returns a typed choice from 2-255 options [X](https://developers.openai.com/api/reference/resources/decisions/methods/create/). It costs $0.10/M input tokens with no output charge [X](https://openai.com/index/decisions-api/). It cannot write free text.

## Measured latency
Reasoning time dominates. Snapshots vary from day to day.

- **GPT-6 Luna**, time to first answer token: 1.09 s with no reasoning, 2.03 s low, 4.85 s medium (its default) [T](https://artificialanalysis.ai/models/gpt-6-luna).
- **Haiku 5.5**: 5.26 s low, 10.08 s medium [T](https://artificialanalysis.ai/models/claude-haiku-5-5). With thinking off, one test measured 1.1 s in total [T](https://vincentvandeth.nl/blog/jev-vs-openai-decisions-api-vs-haiku-5-5-benchmark).
- **Gemini 4 Hydrogen**, low: 5.81 s [T](https://artificialanalysis.ai/models/gemini-4-hydrogen-low).
- **GPT-6.1 Sol**, first token: 1.43 s standard, 0.84 s Fast, 0.99 s Ultrafast; nine chat calls each [T](https://mxchat.ai/openai-ultrafast-pricing-fast-mode/).
- **Decisions API**: median 200-224 ms [T](https://github.com/kartikanand73/decision-api-benchmark); one customer reports p95 under 280 ms [X](https://openai.com/index/decisions-api/). I disregard a 19 ms claim as an outlier.
- **Agents**: model calls take 75-94% of task time [T](https://arxiv.org/abs/2506.16042).

## Techniques
- **Less reasoning** is the largest lever, but it costs accuracy. Turning Haiku 5.5's thinking off at high effort lost 24 points in Anthropic's test [P](https://platform.claude.com/cookbook/latency-optimization-latency-optimization).
- **Connection and state reuse.** OpenAI reports up to about 40% faster runs with 20+ tool calls [X](https://developers.openai.com/api/docs/guides/websocket-mode). Anthropic threads cut first-token time from 0.61 to 0.40 s with four page images [P](https://platform.claude.com/cookbook/latency-optimization-latency-optimization). Today's one-call process gains nothing from this. ureq also does not replay a POST on a stale pooled connection (`src/unit.rs` [P]).
- **Caching.** Anthropic measured no significant gain at 17K tokens, and 1.6 to 1.2 s at 146K [P](https://platform.claude.com/cookbook/latency-optimization-latency-optimization). OpenAI measured 7% at 1,024 tokens and 67% at 150K+ [X](https://developers.openai.com/cookbook/examples/prompt_caching_201). OpenDive's current prompt is far below the 1,024-token minimum.
- **Smaller images** mainly save upload. 1280x720 is 1,196 visual tokens by Anthropic's formula [P](https://platform.claude.com/docs/en/build-with-claude/vision), and 100K extra text tokens added only about 0.25 s [P](https://platform.claude.com/cookbook/latency-optimization-latency-optimization).
- **Accessibility text** is not automatically faster: full trees raised latency in dense apps such as LibreOffice [T](https://arxiv.org/abs/2506.16042). Prune to visible, actionable elements.
- **Speculation** gave 1.27x on OSWorld 2.0 but 1.04x on WeaveBench [T](https://arxiv.org/abs/2612.00870). Defer it.
- **Predicted outputs**: skip. The supported models shut down on 2027-01-14 [X](https://developers.openai.com/api/docs/guides/predicted-outputs).
- **Running an action before the response ends** is risky: the response can still end in a refusal or an error. Limit it to complete, validated, reversible actions.

## Local models
- **Laptop CPU:** Holo 3.1 9B took about 50 s per click on four cores [T](https://github.com/noech373/holo-playground).
- **Laptop iGPU:** Gemma3-4B needed 7.45 s to first token with an image, against 38.55 s on CPU [T](https://arxiv.org/abs/2602.06063).
- **High-end GPU:** UI-Venus-1.5-2B ran at about 0.18-0.56 s per grounding across H200 and RTX 5090 [T](https://arxiv.org/abs/2611.41659). I found no mid-range GPU figure.

Local vision suits an optional GPU mode, not the laptop default.

## Budget to first action, excluding human approval
| Stage | Today (Luna, default effort) | Streamed cloud loop | Hybrid, fast path |
|---|---|---|---|
| Observe and upload | none | 80-200 ms ESTIMATE | 10-50 ms SOURCED, weak [T](https://dev.to/madnessbrains_i/gemini-computer-use-ga-screenshot-loops-coordinate-grids-and-why-accessibility-trees-still-win-2lae) |
| Connect | ~100 ms ESTIMATE | 0, warm ESTIMATE | 0, warm ESTIMATE |
| Model to first answer | 4,850 ms SOURCED | 400-840 ms SOURCED, not computer-use tests | 200-224 ms SOURCED |
| Remaining output needed | ~900 ms, whole plan ESTIMATE | 200-300 ms, first action ESTIMATE | none SOURCED |
| Act and confirm | file action, under 10 ms ESTIMATE | 100-300 ms ESTIMATE | 35-120 ms ESTIMATE |
| **Total** | **~5.9 s ESTIMATE** | **~0.8-1.6 s ESTIMATE** | **~0.25-0.4 s ESTIMATE** |

If 20% of hybrid steps also need the vision model, the mean is about 0.4-0.7 s (ESTIMATE).

## Recommended changes to OpenDive
1. **`src/planner.rs`: make reasoning effort configurable, using `none` or `low` where supported.** Saves about 2.8-3.8 s per call on Luna. Very small change; check plan accuracy.
2. **`src/main.rs`, `src/approval.rs`: stop prompting for each read-only action**, using the existing `Action::writes()`. Saves a human pause per step. This is a safety-policy decision for the owner.
3. **`src/planner.rs`, `src/engine.rs`: stream one action per line**, validate each, and start the first when complete. Saves an estimated 0.5-0.8 s on multi-step plans. Replace the 30 s total timeout with connect and idle limits.
4. **`src/desktop.rs`, `src/engine.rs`, `src/planner.rs`: build the hybrid path.** In-process UI Automation, click/type actions, pruned elements sent to the Decisions API. Largest gain (~6 s to ~0.3 s per step), most work. It sends screen text off the device, so it needs new consent.
5. **`src/main.rs`, `src/planner.rs`: add the vision fallback loop** on one persistent connection (OpenAI WebSocket or Anthropic threads). Do this after 4.
