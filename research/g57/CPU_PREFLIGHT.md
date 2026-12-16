# CPU-first preflight, 2026-12-16

First neural CI 49722598889: pinned model and TensorFlow CPU installed; import of tensorflow.lite.Interpreter failed, no model inference. Use standalone Google LiteRT 2.1.0, verified Linux CPython 3.12 wheel availability; import path ai_edge_litert.interpreter.Interpreter.

Internal conversation CPU environment: 5 visible logical cores, 5.8 GiB RAM, 30 GB free; NumPy/PyTorch present, TensorFlow/TFLite/LiteRT absent. GitHub DNS failed; real weights and runtime cannot be obtained in this container. The amended adapter and test double test suite were copied into the container and executed locally: 5/5 passed in 0.049 s (syntax, 384-sample overlap emission delay, prefix, recurrent state/reset, silence and invalid inputs). This is not real neural inference or accuracy evidence.

Local tested SHA-256:
- g57_dtln.py: 14fcf772e8299b96ea2447f7cb918ba3add233dd9e6f812b6fdbf38bf01e6a22
- test_g57_adapter.py: 754d8341550edb5996231153b841d531a8680ed6c25fe20d542ad56a0100d9b0

CI now explicitly requires device-free adapter tests, real pretrained CPU inference, prefix/reset checks and five two-second synthetic inference timing trials before downloading the full corpus. Preserve the separate preflight logs and model hashes on failure. No benchmark threshold or held-out speaker changes. CPU smoke timing is not G5 end-to-end latency.
