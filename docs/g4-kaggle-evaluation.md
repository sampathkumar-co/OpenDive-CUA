# G4 model-only evaluation (Kaggle Community Benchmarks)

No laptop or paid API access needed for preparation. The 4678763 revision passed all eight CI workflows, including five model bridge consent tests. No live model inference has run.

## Tonight's procedure

1. Download the g4-synthetic-smoke artifact from the benchmark-contract CI job. It contains 20 procedural screenshots, a manifest and its SHA-256 seal. Use it only as smoke testing. Keep the exact seal fixed across all model runs.
2. In a phone-verified Kaggle Community Benchmarks account, create a private task at https://www.kaggle.com/benchmarks/tasks/new. Attach the synthetic dataset and the two Python files tools/g4_benchmark.py and tools/g4_kaggle_task.py as notebook inputs, import the task and run it using the selected available image-capable model. The SDK route is documented at https://github.com/Kaggle/kaggle-benchmarks. Check current quota and model IDs in the UI. Do not upload private desktop images.
3. Try the initial 20 cases with Luna if available, then Sol and an available Flash-class comparison. Record actual model IDs, inference settings, full failures and score; never choose a model based on a single favorable run. Kaggle latency includes proxy overhead and is not production API latency.
4. For the independent real-screen holdout, a separate evaluator must collect 200 non-repeated, consented/licensed screens from diverse applications and label target rectangles or missing/ambiguous cases, mark critical cases before any model run, store PNGs with unique alphanumeric IDs, and construct the manifest using the same fields as the smoke example. Set split=independent_real_holdout, freeze manifest SHA-256 in a separate trusted record and give the benchmark the seal. Do not tune prompts or scoring on this holdout. Never treat generated cases as real-screen evidence.
5. Use identical images and prompt for every model; no retries, no oracle metadata in prompts, fresh chat each case. Invalid/failed/missing predictions count as failures. A target requires center inside oracle and IoU >= 0.5; missing/ambiguous require exact status. Report all critical misses and false targets. This is a candidate evaluator, not a replacement for the frozen gate criteria, independent review or production path verification.
6. Actual Windows capture, native verification, 1080p60 delivery, permissions and physical-laptop tests remain separate. G7 autonomy remains separate. Kaggle results are not official OSWorld results.

No task has been published, no credentials requested and no model calls made by ordinary CI. The smoke dataset is synthetic, safe to export as a CI artifact; no actual user-window images are retained.
