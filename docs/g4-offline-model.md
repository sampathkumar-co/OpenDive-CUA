# G4 offline point proposals

The opt-in Windows desktop broker accepts the existing JSON `visual_model` request.
Start `opendive desktop-session --execute --trusted-desktop-session --goals --local-visual-model`
with the visual-ocr feature and an absolute trusted interpreter in `OPENDIVE_LOCAL_PYTHON`.
Append `--visual-input` only for a separately approved click with a caller-specified witness.
`OPENDIVE_LOCAL_MODEL` accepts Qwen/Qwen3-VL-2B-Instruct (default) or Qwen/Qwen3-VL-4B-Instruct.
Only pre-existing trusted dependencies and pinned cached safetensors are supported.
The worker uses offline Hugging Face loading, disabled remote code and a restricted
environment. Process supervision bounds cancellation and lifetime. This trusted
interpreter is not an OS network sandbox. The separate existing cloud mode
requires its own model flag and per-image approval. No automatic cloud fallback.

The ready event includes package versions and a cache probe. A positive probe
only allows an attempt. It cannot prove all weights are present or fit.
The development laptop has a 4096 MiB RTX 2050 with 3544 MiB free at observation.
The routing environment lacked torch, transformers, Pillow, huggingface-hub and
safetensors. No local model download or inference occurred. A cold worker loads
weights on each cache miss. No real-time latency claim is supported.

A fresh approved capture precedes every lookup. Only the last proposal is
reused, keyed by request including process identity, geometry and image digest.
Revocation clears it. A crop only yields a proposal. For whole-window input,
normalized coordinates map by floor and clamp the endpoint to the last pixel.
The 3 by 3 click footprint preserves the point and is not a model-estimated box.
Edges, malformed or ambiguous responses and self-reported confidence below
0.90 cannot trigger input. This threshold is a conservative development choice
and has no empirical calibration. The broker requires distinct exact click
approval, rechecks the full frame and tests a previously absent OCR witness twice.
That witness alone cannot establish arbitrary task completion.

For offline review, pipe Kaggle measurements.jsonl into
`cargo run --locked --example g4_review`. This cross-checks nested proposals
against recorded model, revision, digest, size and crop offset with the same Rust
mapping and confidence threshold. It does not authenticate notebook provenance
or independently recompute PNGs. Each row receives a verdict. Missing or invalid
proposals produce a nonzero exit after reporting. No rows are sent to the broker.
