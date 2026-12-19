# Private GUI grounding development runs

All screens are rendered in the notebooks. No private screen capture or frozen qualification input was used. Each run was private on Kaggle using short-lived NVIDIA Tesla T4 jobs. No local weight downloads. The three existing submissions were complete before the hybrid job was launched. The local output named g4-specialized.jsonl had duplicated the failed first version. Its SHA matched g4-specialized-v1.jsonl before retrieving the second version. The earlier detector and specialist attempts failed to locate a system font. Those submissions and failures remain separate. The second versions use the font bundled with Pillow.

## Measurement scope

Each settings layout was generated at 960×540 and 1920×1080. Full and fixed crop versions have independent target rectangles derived from drawing intent. The same layout is repeated across queries. This small correlated sample is unsuitable for extrapolating to arbitrary applications. Timed inference includes image preparation, synchronized prediction, decoding and point mapping where applicable. Model load, Windows capture, broker interaction, permissions, OCR and outcome verification are excluded. Nearest-rank warm p95 includes all timed calls except the first per condition. The first crop remains included even if shape-dependent initialization is slow. Memory is peak allocated CUDA memory. Only the hybrid job records host peak RSS.

## Specialist results

Private [point grounding v2](https://www.kaggle.com/code/sampathk150/opendive-specialized-g4-261218/version/2) returned 72 predictions. Both [UGround-V1-2B](https://huggingface.co/osunlp/UGround-V1-2B) (Apache 2.0) and [ShowUI-2B](https://huggingface.co/showlab/ShowUI-2B) (MIT) use Transformers with Qwen2-VL, pinned revisions and different coordinate systems. UGround uses a 1000-unit scale. ShowUI uses unit coordinates. Each dimension maps by floor of scaled coordinate times actual input dimension, clamped to its last pixel and translated by crop offset.

| Configuration | Full hits / 12 | Crop hits / 12 | False proposals / 8 negatives | Load incl. retrieval s | Cold ms | Full warm p95 ms | Crop warm p95 ms | Peak MiB |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| UGround FP16 |4|6|8|31.58|14035|40570|12857|4977|
| UGround NF4 |4|6|8|10.16|11490|41210|13326|2298|
| ShowUI FP16 |4|6|8|30.00|2114|2956|1795|4682|

Every condition found both search icons and both small plus icons in both views. Every dense row query failed. Cropping recovered the two save buttons. Every negative yielded a point including absent and ambiguous controls. NF4 reduced memory without improving correctness or warm latency. The later load may reuse files. Pairwise agreement within 2% of screen height accepted 10/24 proposals for each UGround precision paired with ShowUI. Both models were correct in only six accepted cases for each pairing. The NF4 pairing accepted one negative. An agreement flag alone cannot safely authorize input.

## Detector results

[1280 v2](https://www.kaggle.com/code/sampathk150/opendive-detector-g4-261218/version/2) and [640 v1](https://www.kaggle.com/code/sampathk150/opendive-small-detector-g4-261218/version/1) use the MIT icon_detect_v3 component of [OmniParser v2](https://huggingface.co/microsoft/OmniParser-v2.0). The notebooks verify the TorchScript SHA-256 before loading. Predictions use a top-left aligned padded square, sigmoid score threshold 0.05 and NMS IoU 0.45. The primary question is whether any retained box center falls inside the intended rectangle. The detector has no query semantics. It cannot reject absence or assign the desired action by itself.

| Side and dtype | Full coverage / 8 | Crop coverage / 8 | First call ms | Full warm p95 ms | Crop warm p95 ms | Peak MiB |
|---|---:|---:|---:|---:|---:|---:|
|1280 FP32|8|4|6798|459.00|3517.19|1642|
|1280 AMP|8|4|2318|214.70|3650.54|1516|
|640 AMP|6|4|5288|103.24|3581.86|586|

The smaller full view lost both dense targets. Cropping lost all icon targets at both sizes. The 640 run also evaluated eight negative queries, excluded from positive detection coverage. Model load after retrieval took 1.812 s for 1280 and 2.400 s for 640. The 1280 AMP first call followed FP32 with the same network. Both modes show shape-dependent first-call costs. A resident detector could generate candidates within budget in this environment, but latency including semantic selection and capture remains unqualified. A T4 measurement is not a laptop RTX 2050 result.

## Alternatives and constraints

[UI-TARS 1.5 7B](https://huggingface.co/ByteDance-Seed/UI-TARS-1.5-7B) and [OS-Atlas Base 7B](https://huggingface.co/OS-Copilot/OS-Atlas-Base-7B) both list Apache 2.0 and require roughly 14 GB at FP16 for nominal parameters alone. [SeeClick](https://github.com/njucckevin/SeeClick) would require its earlier Qwen-VL stack and separate weight terms review. No benchmark scores are assigned to these untested alternatives. The smaller two-billion-parameter models already exceeded the 4 GiB laptop VRAM envelope in FP16. Runtime conversion to ONNX, DirectML or TensorRT has not been validated here. An acceleration backend alone cannot resolve false target selection. Keep the current detector as a candidate source, and require independent identity, ambiguity and authorization checks. Any new deployment must review licenses including model components independently.

## Detector and embedding hybrid

The completed private T4 run measured 68 cases. At side 640 it localized 2/22 positive targets. At side 1280 it localized 1/22. Both configurations abstained on all 12 negative cases. Cached ranking p95 was 20.42 ms at 640 and 20.84 ms at 1280 over eight hits each. These measurements exclude initial detection and crop encoding. CUDA peak memory was 895 MiB at 640 and 1829 MiB at 1280. The margin gate suppressed false positives and also rejected most positives. This architecture is unsuitable for execution. The runtime exposes detector boxes for review and leaves semantic execution to independently verified routes.
