# G2–G4 integration checkpoint

This checkpoint extends the review-only perception architecture from e04299f. The native UIA and browser execution paths still own their permission and outcome checks. A native-first desktop vision request can use remote review only after the native selector reports absence before mutation. Unsupported and uncertain native mutations stop on the existing route. Browser execution continues through its own session and approved origins.

## Configure perception

Run opendive vision-providers to inspect the adapter capabilities and the selected profiles without capturing pixels, loading keys, or making a network request. These capabilities describe the adapter. Model entitlement and support for optional settings depend on the account and service. The worker surfaces provider rejection rather than retrying with altered settings.

Set OPENDIVE_VISION_CONFIG to one JSON object. For example:

    {
      "primary": {
        "provider": "anthropic",
        "model": "claude-haiku-5-5",
        "timeout_ms": 6000
      },
      "fallback": {
        "provider": "openai",
        "model": "gpt-6.2-sol",
        "effort": "low",
        "detail": "high",
        "structured_schema": true
      }
    }

The providers are openai, anthropic, gemini and compatible. For compatible, supply an explicit canonical HTTPS endpoint ending in /chat/completions. Use the service's precise model identifier. Built-in destinations are fixed. Supply keys from trusted secret injection through the environment indicated by vision-providers. The primary and fallback compatible profiles use different environment variables. Do not include credentials in configuration values or endpoint paths. OPENDIVE_VISION_MODEL still selects a model in the legacy default OpenAI profile.

Reasoning options are adapter-specific and optional. Leave effort unset to use the provider default. The initial implementation accepts PNG and a single complete structured text proposal. The OpenAI Responses adapter can optionally request strict JSON Schema. Streaming, native computer-use tool calls, arbitrary headers, and image URLs are outside this adapter. Gemini uses a native inline image and a JSON media-type request. Anthropic uses the versioned Messages API with explicit PNG metadata. Compatible endpoints must support the OpenAI-style image URL data encoding and final text response. [OpenAI Responses](https://platform.openai.com/docs/api-reference/responses) [Anthropic Messages](https://platform.claude.com/docs/en/api/http/messages) [Gemini GenerateContent](https://ai.google.dev/api/generate-content)

Omit max_image_side for the original resolution. An explicit maximum downsamples the same approved region without clipping its context. A review records both the original and transmitted digests. Candidate boxes remain normalized to the approved frame region under the requested coordinate schema. The local worker keeps its existing pinned models and checks the returned image digest before projection.

## Safety and reliability

| Boundary | Enforcement | Remaining evidence |
| --- | --- | --- |
| Screen transmission | Capture approval and separate upload approval for the concrete destination, query, window, process lifetime, region and image digest. Fallback requires a second upload approval and only follows supported unavailability statuses. | Live service compatibility and private deployment egress policy. |
| Credentials | Keys are excluded from JSON settings, worker IPC and browser/desktop child environments. The dedicated visual worker receives its selected credential. Fixed TLS destinations or an explicit HTTPS endpoint, redirect disabled, no implicit proxy and bounded response. | OS credential-store integration and review of unrelated trusted user processes are outside this checkpoint. |
| Screen text and provider output | Instructions treat screen contents as untrusted. Strict local validation rejects action fields, tool outputs, refusals, partial replies, invalid coordinates and missing target identity. Review records carry executable_target false. | Broader independent prompt-injection and semantic false-positive corpus. |
| Mutation and staleness | AI vision requests with a mutation witness are rejected. Independent client visual actions still require their explicit approval, fresh pixel identity and separate outcome checks. The native-first dispatcher declines fallback after uncertain mutation. | No model or review cache entry has execution authority. Full reflex qualification remains open. |
| Worker lifecycle | Existing supervised worker enforces its deadline, limits request/reply size and kills cancelled children. The local review cache retains one equal-frame result for at most two seconds and invalidates on another broker operation or revocation. | No system-wide duration, allocation, queue or concurrency claim. |
| Outcomes | Existing G2 and G3 verifiers remain required. Vision target, absent, ambiguous and uncertain outcomes are proposals. | A matched development result does not establish application execution success. |

## Remaining requirements

| Area | Current evidence and gap |
| --- | --- |
| G2 desktop | The branch contains native UIA and classic providers, menu/navigation, window-scoped identity and an owned cross-window drag route. Production diversity, representative 30-task/150-trial qualification, multi-monitor and DPI evidence, and the 10 ms dispatch standard remain open. |
| G3 browser and API | Prior Windows regression verified 150/150 workflows in two runs with 630 operations each and no outside fixture requests. Dispatch p95 was 19.351 ms and 17.350 ms. Nested frames, popup/tab and protected-origin coverage need representative external qualification. |
| G4 providers | Four remote adapters share the bounded perception envelope and retain the supervised local path. Provider wire format and refusal tests are offline. Live credentials, capability introspection and model-specific options still need independently authorized per-provider validation. |
| G4 reflex | Capture and state-event hints, exact-frame review reuse and invalidation are present. Semantic tracking across changes, shared cross-route reflex and independently qualified immediate execution remain open. |
| G4 transient capture | The separate audit kept 15 misses over four traces. Among the original three misses, one producer interval had no WGC timestamp and two overlapped samples without tile edges. Event hints proved refresh-worthy state and cannot prove the corresponding pixels were presented. A fresh foreground and presentation-correlated trace is still required. |
| Optimization | Existing comparison retained full-frame context and measured provider latency and token usage. The 250 ms perception target remains unmet. A system-wide before/after workload should follow the remaining integration work. |
| Frozen qualification | Inputs, requirements and scoring are preserved. Formal G2–G4 and combined runs remain open. This checkpoint does not freeze the implementation. |

Existing experimental results, exact token counts and cloud comparison are in [the G4 evaluation](../../research/g4_comparative/HAIKU.md). The preserved per-pulse measurements are in [the transient audit](../../research/g4_comparative/README.md#transient-evidence).
## Anthropic Messages streaming

An Anthropic provider profile can opt into `"streaming": true`. The adapter
records the first nonempty text delta and waits for the final message event
before validating a proposal. It merges cumulative usage fields and discards
reasoning text. Unsupported content blocks, malformed or incomplete
streams, and non-successful stop reasons end the attempt without a proposal.
Remote transmission approval and review-only results apply as before.
[Claude Messages streaming](https://platform.claude.com/docs/en/build-with-claude/streaming)
