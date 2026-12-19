# Accuracy-first vision development evaluation

This private comparison uses Kaggle Benchmarks Model Proxy for remote inference and a separate private GPU notebook for open weights. Kaggle's benchmark entitlement is scoped to evaluation. OpenDive's existing authorized OpenAI runtime is separate. These experiments used Kaggle allowances and did not call the production OpenAI endpoint.

The authenticated CLI listed the tested models and showed an initial $10 daily and $100 monthly inference allowance and 29.97 GPU hours remaining. The CLI documents dynamic rate limiting. There was no fixed account requests-per-minute number in the inspected outputs. No rate-limit failure occurred in these API runs. See [Kaggle Benchmarks](https://www.kaggle.com/docs/benchmarks), the [official CLI workflow](https://github.com/Kaggle/kaggle-cli/blob/main/docs/benchmarks.md) and the [SDK guide](https://github.com/Kaggle/kaggle-benchmarks/blob/ci/user_guide.md).

## Inputs

The private generated-layout task contains 16 requests about four generated surface families, each rendered at one or two scales. It tests icon-only controls, dense custom interfaces, menu items, duplicate controls and absent controls. The release-shelf goal asks for a first step from a multistep instruction. It does not verify a complete multistep workflow. A separate eight-case task uses two real dialogs created by the owned Windows fixture, captured one HWND at a time. Native target rectangles come from independently identified button handles. No unrelated windows, personal data or frozen qualification inputs were used.

Each API call receives pixels and a natural-language goal. The scorer compares the returned normalized point against the independently recorded target rectangle. Identity prose and coordinates are kept in the raw evidence. The table scores coordinate and response correctness, with no separate blind annotation of identity prose. Strict response validation requires a string identity. It counted null identities as format failures even when the model correctly abstained. Some calls reuse the same UI image with different goals, so results are correlated. Scale variants are image renderings and do not substitute for a physical Windows DPI campaign.

| Model and set | Correct | Target hits | Absent rejected | Ambiguity rejected | False targets on negatives | Perception p95 | Input / output tokens |
|---|---:|---:|---:|---:|---:|---:|---:|
| Gemini 3.8 Flash, generated | 16/16 | 10/10 | 4/4 | 2/2 | 0/6 | 8.713 s | 19,722 / 6,265 |
| GPT-6.2 Sol, generated | 16/16 | 10/10 | 4/4 | 2/2 | 0/6 | 2.494 s | 26,571 / 495 |
| GPT-6 Luna, generated | 15/16 | 9/10 | 4/4 | 2/2 | 0/6 | 4.374 s | 26,571 / 2,265 |
| Gemini 3.1 Pro Preview, generated | 12/16 | 10/10 | 1/4 | 1/2 | 1/6 | 6.126 s | 19,722 / 2,786 |
| Gemini 3.8 Flash, native | 7/8 | 5/5 | 1/2 | 1/1 | 0/3 | 18.042 s | 9,703 / 4,837 |
| GPT-6.2 Sol, native | 7/8 | 5/5 | 1/2 | 1/1 | 1/3 | 1.586 s | 2,733 / 201 |
| GPT-6 Luna, native | 6/8 | 5/5 | 0/2 | 1/1 | 1/3 | 1.815 s | 2,733 / 720 |

Each of the 88 evaluated rows used one call and reported usage. End-to-end research timing starts at image preparation and includes the API and validation. It excludes production capture, permission and action verification. No API meets the original 250 ms target in this sample. GPT-6.2 Sol led the combined accuracy and latency comparison together with Gemini Flash on strict accuracy, but returned a spurious native target for Save As. Keep selective model fallback review-only. The 95% qualification requirement remains unverified.

## Reproduce

Run the private task with the authenticated CLI and check the free allowance before running any models. Push the generated task by its decorator name. Kaggle runs a default model during task creation. After completion, schedule other permitted models and download the run outputs.

    kaggle benchmarks quota
    kaggle benchmarks tasks push opendive-g4-accuracy -f research/g4_accuracy/api_task.py
    kaggle benchmarks tasks status opendive-g4-accuracy
    kaggle benchmarks tasks download opendive-g4-accuracy -o evidence/integration/api-accuracy

Use tools/g4_native_accuracy_frames.py and native_task.py to regenerate the private native task. Keep the captured base64 images out of Git. Run summary.py on the returned JSONL files to independently recompute the rectangle and abstention scores.

The 7B notebook selects full FP16 when the assigned GPUs have enough memory for the pinned safetensors checkpoints. Single-GPU allocation below the configured memory threshold uses NF4. No weights are downloaded to the development PC. The [UGround-V1-7B card](https://huggingface.co/osunlp/UGround-V1-7B) and [Qwen2.5-VL-7B-Instruct card](https://huggingface.co/Qwen/Qwen2.5-VL-7B-Instruct) identify the architectures and Apache 2.0 licensing. The notebook requests the specialist's native coordinate format and the generalist's structured status, identity and point. The specialist lacks an explicit abstention output.

## Completed 7B GPU run

The [private notebook](https://www.kaggle.com/code/sampathk150/opendive-g4-7b-accuracy-development/version/1) ran both checkpoints in full FP16 on two Tesla T4 GPUs. Each model completed 16 cases. UGround scored 6/16, including 6/10 target hits and six false target proposals on the six negatives. Qwen2.5-VL scored 2/16, with 0/10 target hits, one false target proposal and one invalid response. Qwen sometimes returned plausible pixel coordinates despite a normalized-coordinate instruction, including an x-coordinate above 1000. The original scorer rejected that output. It also selected the wrong row or abstained on positive cases. The coordinate interpretation cannot be repaired reliably by guessing the units.

UGround perception p95 was 32.777 s. Qwen2.5-VL perception p95 was 6.479 s. Initialization including weight retrieval took 133.1 s and 148.0 s respectively. Summed peak CUDA allocation was approximately 17,030 and 17,214 MiB. T4 measurements do not predict local Windows GPU performance. Both models remain review-only.

After the private comparison the CLI reported $0.21 used against the model allowance, with $9.79 daily and $99.79 monthly remaining. GPU allowance showed 29.73 hours remaining, down from 29.97 before launch. These are account snapshots, and the initial total may have contained other previously recorded use.

## Runtime and regression results

The runtime supports a shared frame-bound envelope for the local worker and the separately authorized remote provider. Both validate the capture extent and image digest. The authorized remote response can include a bounded semantic description. A native-first request with an approved native goal only reaches model review after the compiler proves pre-mutation absence. Deterministic success, mismatched scope and unavailable offline inference were verified on an owned Windows fixture. Existing G3 workflows continue through their deterministic route. No production key was used, so the revised production bounding-box schema has local validation and does not inherit the Kaggle point-prompt accuracy numbers.

The exact Windows release is built from 4370b9dbb52fd67005d3af37737308fb48a523a7. All 150 controlled G3 workflows passed with zero outside requests and dispatch p95 of 18.186 ms. The earlier Linux AT-SPI failure was a remote method error during an editable text trial. Its unchanged workflow passed on attempt 2, so no root cause or permanent fix is asserted. The frozen inputs were not edited.
