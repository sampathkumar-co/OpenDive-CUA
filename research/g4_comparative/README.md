# Paired development evaluation for OpenDive G4

This comparison extends b0411cf with research fixtures and preserves the OpenDive runtime and frozen inputs. All checkpoints and model slugs are recorded in the task sources. Every inference produces a review proposal only. No evaluation executes desktop input.

## Cases and measurements

The paired generated task repeats the existing 16 independent development requests under two conditions. The full and crop runs are scored against the same intent and target rectangle, transformed into the visible crop. The crop policy uses preselected layout regions and never reads the oracle rectangle to select a region. This measures a known-region policy, so the observed latency excludes region discovery. The second task uses 12 new queries across three owned native Windows dialogs and a crop retaining the bottom 55% of the window. The native crops omit contextual text on purpose. They are separate cases from the historical color chooser and save prompt.

Timing covers preparation, inference and parsing into the proposal on the tested backend. First-call latency is observable. Provider backend cold-start state, private backend VRAM and RAM are unavailable through Kaggle Benchmarks. Local and Kaggle GPU run files keep the counters that the respective runtime exposes. The GPU notebook reports peak CUDA allocations. The GGUF runtime samples GPU usage after each call and tracks process peak resident memory. After-call usage is a snapshot rather than peak VRAM.

The API task has one call per row. Token counts come from the provider. An inference has no independent application outcome, so cost per verified operation is undefined. Quota cost per correct proposal can be calculated over the observed account delta. Dollar-denominated usage here is free allowance consumption.

## Reproduce

Run only with the existing authenticated Kaggle account and remaining free quota. The SDK task publishes nothing without a separate publish action. The two native task generator scripts hold only fixed synthetic content in their source. Captured image bytes and the generated upload stay outside Git.

    kaggle benchmarks quota
    kaggle benchmarks tasks push opendive-g4-context-dev -f research/g4_comparative/api_context.py
    kaggle benchmarks tasks run opendive-g4-context-dev -m gpt-6.2-sol
    python -B research/g4_comparative/compare.py <measurement-files>

Use a separate staging folder containing a notebook and the corresponding metadata as kernel-metadata.json. The small run pins published Holo and GUI-Owl checkpoints. The large Q4 run uses official weights. The Q3 retry uses pinned quantizations of the same model families from a community publisher. Q4 and Q3 results are distinct configurations. The H Company hosted Holo4 API is paid. The large notebook tests published weights only using free Kaggle GPU allocation. The hosted Holo3.1 allowance requires an H API key that is absent in this environment.

For the local run use the same generated fixtures with local_runner.py. It starts a loopback-only llama.cpp server and makes no remote inference requests. The test compares pinned Q4 weights and an F16 projector with the Kaggle FP16 checkpoint separately.

## Transient evidence

pulse_audit.py reads prior development traces and distinguishes producer-oracle gaps, absence of a WGC timestamp inside the interval, and timestamps without expected tile edges. Across four completed traces, 15 pulses missed at least one edge, nine had no WGC timestamp in the interval and six had at least one timestamp without the expected edges. Those observations cannot determine whether each pulse was presented by DWM. WinEvents and pixel edges remain separate channels. Both attempts for a new physical trace stopped before capture because the disposable window lacked foreground focus. The activation tool returned a Windows sandbox launch failure.

The frozen contract and suites are unchanged. No capture failures were converted into observed changes.
