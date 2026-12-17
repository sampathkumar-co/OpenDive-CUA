# G4 private GPU development run

[Private version 1](https://www.kaggle.com/code/sampathk150/opendive-private-g4-dev-261217/version/1) was submitted on 17 December 2026 using Kaggle CLI 2.2.5 with a 2,100 second limit and NvidiaTeslaT4 accelerator. The authenticated `kaggle quota` command showed 29 of 30 GPU hours remaining before submission. This is personal, internal, non-commercial research under [Kaggle terms](https://www.kaggle.com/terms). No endpoint, competition, payment, private desktop imagery, attached datasets or account secrets are involved. The notebook generates all images on Kaggle and downloads model weights there only.

[Second private run](https://www.kaggle.com/code/sampathk150/opendive-private-g4-prompt-261217/version/1) has a 1,400 second limit. The first 2B run returned unsupported fields instead of the requested status. The second asks for the target first, specifies literal JSON keys and separates unique targets from abstentions. Neither the parser nor the expected outcomes changed. This run compares both models in FP16 and adds four cases on a new dark audio preferences screen. Both runs use the same pinned revisions.

## Selection

The [Qwen3-VL report, table 4](https://arxiv.org/pdf/2511.21631#page=18) reports ScreenSpot Pro scores of 48.5 and 59.5 for its 2B and 4B instruct models. Those results motivate testing size and precision together, and give no basis to assume 95% accuracy. The [2B](https://huggingface.co/Qwen/Qwen3-VL-2B-Instruct/tree/89644892e4d85e24eaac8bacfd4f463576704203) and [4B](https://huggingface.co/Qwen/Qwen3-VL-4B-Instruct/tree/ebb281ec70b05090aa6165b016eac8ec08e71b17) checkpoints use Apache 2.0 and a shared [Transformers interface](https://github.com/QwenLM/Qwen3-VL). A nominal 2B or 4B parameters at two bytes each implies roughly 4 or 8 GB before overhead. One GPU loads one model at a time. The notebook uses safe tensor weights and no custom remote model code.

Other candidates reviewed include [UI-TARS 1.5 7B](https://huggingface.co/ByteDance-Seed/UI-TARS-1.5-7B), an Apache 2.0 agent with a nominal 14 GB FP16 weight budget before activations, [ShowUI](https://huggingface.co/showlab/ShowUI-2B), a compact MIT-licensed checkpoint with a different action format, [OmniParser](https://github.com/microsoft/OmniParser), which requires an additional target selection stage and separate component license review, and [SeeClick](https://github.com/njucckevin/SeeClick), which uses an older stack. No independent scores are claimed for those alternatives.

## Reproduction

Use only an authorized personal account. Use a fresh staging folder containing only `ground.ipynb` and `kernel-metadata.json`, set a unique private notebook ID for your account, and check free quota first. The [metadata format](https://github.com/Kaggle/kaggle-cli/blob/main/docs/kernels_metadata.md) requires an account handle, never an API key.

```powershell
kaggle quota
kaggle kernels push -p $stage --accelerator NvidiaTeslaT4 -t 2100
kaggle kernels status $kernel
kaggle kernels output $kernel -p $evidence --file-pattern '^measurements\.jsonl$'
python report.py "$evidence/measurements.jsonl"
```

To reproduce the first experiment, stage `version1.ipynb` as `ground.ipynb` and `first-metadata.json` as `kernel-metadata.json`. Run the notebook only on Kaggle. The report uses the Python standard library. The notebook pins inference libraries and records the Kaggle runtime and device. Compare the revisions, GPU and versions before pooling any measurements.

Each condition uses the same twelve prompts and images across two resolutions, including a repeated dense target with a fixed crop. The model sees a query plus image. The renderer independently supplies the expected status and full-frame bounds. For each axis map to the crop offset plus the smaller of dimension minus one and floor of normalized coordinate times dimension divided by 1000. A hit requires the right status and a point within the half-open rectangle. Missing and ambiguous controls require the corresponding abstention. Invalid outputs and inference exceptions fail the case. A failed load yields an incomplete condition. Self-reported confidence has no calibration guarantee. A point hit alone never authorizes input.

Elapsed time includes preprocessing, synchronized GPU generation and decoding. Model load is timed separately. The first call is included. Peak memory is CUDA allocated bytes on the active GPU, excluding other processes and allocator reserves. Twelve samples give a nearest-rank p95 equal to the maximum. No result establishes generalization to unfamiliar applications, actual Windows DPI handling, independent postconditions, the original box-based evaluator or frozen qualification.

## First run on a Kaggle Tesla T4

| Model | Valid schema | Correct | Icon | Dense including crops | Ambiguous | Absent | Median ms | p95 ms | Peak MiB |
| --- | --- | --- | --- | --- | --- | --- | ---: | ---: | ---: |
| 2B FP16 | 0/12 | 0/12 | 0/2 | 0/4 | 0/2 | 0/2 | 2996.6 | 8117.2 | 5134 |
| 2B NF4 | 0/12 | 0/12 | 0/2 | 0/4 | 0/2 | 0/2 | 3810.7 | 5021.2 | 2661 |
| 4B FP16 | 12/12 | 4/12 | 2/2 | 0/4 | 0/2 | 2/2 | 4585.6 | 10107.3 | 10318 |
| 4B NF4 | 12/12 | 4/12 | 2/2 | 0/4 | 0/2 | 2/2 | 3958.3 | 6892.0 | 4808 |

NF4 reduced measured peak allocation for both sizes. Median latency increased for 2B and decreased for 4B. Neither crop recovered the dense target. A schema error counts as a failure even if an invalid record includes plausible coordinates. This exercise measured model grounding only. Do not enable automatic execution from these predictions.

The private measurement file SHA-256 is `8D7C1A88CCC8708AA9C340E41B75BE50A958E178CFB6BE1F3811FD291D16B662`. Raw generations, failures and timing remain in the private notebook output.

## Second T4 run

The literal schema prompt helped 2B on two original cases but regressed 4B on that set. Both models passed one of four new audio interface cases. Neither rejected either ambiguous request or solved any of the four dense tasks.

| FP16 | Valid | Correct | Original | Median ms | p95 ms | Peak MiB |
|---|---:|---:|---:|---:|---:|---:|
| 2B | 8/16 | 3/16 | 2/12 | 1771.8 | 8073.0 | 5178 |
| 4B | 3/16 | 1/16 | 0/12 | 2547.7 | 8176.9 | 10403 |

Second measurement SHA-256 25dd79ecf4975104b657bf48147b354e2ce76d0e7c1bf54a61a6532594daae93. The two private outputs retain invalid generations. For reproduction of the first run, stage version1.ipynb as ground.ipynb and first-metadata.json as kernel-metadata.json with a fresh private ID.
