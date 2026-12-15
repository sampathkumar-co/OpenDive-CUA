# G5 interruption research — 2026-12-15

Development only; not qualified. Base 522eb5f. No microphone, speaker, real user audio, external audio transmission or computer action in these experiments. Original acceptance contract unchanged.

## 1. Native SAPI endpoint ablation

Same 12 paced PCM trials as prior baseline. Test-only settings: EndSilenceTimeout=50 ms, EndSilenceTimeoutAmbiguous=80 ms, ResponseSpeed=40, ComplexResponseSpeed=80. Live defaults unchanged.
All 12 commands and stop phrases were recognized, but all 12 missed interruption target. Nearest-rank p95 (n=12): response 545.723 ms, confirmed stop 512.065 ms, output completion 1204.866 ms. Baseline 531.099 / 513.372 / 1178.576 ms. No meaningful improvement. See paced-fast-endpoint.log.

## 2. Streaming keyword spotting ablation

Upstream model: https://github.com/k2-fsa/sherpa-onnx/releases/download/kws-models/sherpa-onnx-kws-zipformer-gigaspeech-3.3M-2024-01-01.tar.bz2
Python 3.13, isolated venv: sherpa-onnx==2.0.4, sherpa-onnx-core==2.0.4, numpy==2.5.5, sentencepiece==0.2.3. CPU, one thread, int8 model, model hashes in logs. No assets committed.
42 generated clips, two voices and three voice/rate settings; 12 positive and 21 negative compound utterance trials. Fed 20 ms chunks faster than real time, measuring audio position (not wall-clock latency); real-time option available but not required to reject this candidate. Threshold .25, trailing blanks 1 or 0. Both settings detected 9/12 positives, all missed "stop opendive", and produced 6/21 false triggers (negated/quoted stop phrases). With 1 trailing blank zero positives within 250 ms; with 0 trailing blanks one positive within 250 ms. Both detected-only p95 525.125 ms. Do not deploy as stop authority.

## 3. Conservative preemption experiment

A separate causal DSP gate subtracts the best single delayed/scaled render reference from each 20 ms PCM frame and latches a pause request on three residual speech frames. It pauses on any speech (including ordinary speech); it is NOT semantic stop confirmation and cannot resume or act. Frame-index timing only, with synthetic echo/noise; no worker integration. Clean, single-path echo: 12/12 stop samples paused, 12/12 ordinary speech paused by design, 0/12 echo-only false pauses. p95 speech onset to pause request 124.625 ms. Stress campaign adds a second echo path, fractional-ms delay and stronger noise, with identical detector: all 12 echo-only cases triggered and all 24 speech cases failed the onset-to-pause criterion (premature triggers). Reject the simple single-path model as a production solution. A real acoustic echo canceller, independent holdout, physical endpoint validation and supervised quiescence tests are required.

## Reproduce (Windows PowerShell, repo root)

    .\tools\windows-g5\build.ps1
    .\target\g5\voice.exe --paced-fast-endpoint
    python -m venv target\g5\kws-venv
    .\target\g5\kws-venv\Scripts\python.exe -m pip install sherpa-onnx==2.0.4 numpy==2.5.5 sentencepiece==0.2.3
    # Download/extract upstream model archive into target/g5 first.
    .\tools\windows-g5\generate-kws-fixtures.ps1 -OutDir target\g5\kws-fixtures
    $model = 'target/g5/sherpa-onnx-kws-zipformer-gigaspeech-3.3M-2024-01-01'
    $py = 'target/g5/kws-venv/Scripts/python.exe'
    & $py tools/windows-g5/kws_bench.py --model $model --fixtures target/g5/kws-fixtures --blanks 1
    & $py tools/windows-g5/kws_bench.py --model $model --fixtures target/g5/kws-fixtures --blanks 0
    & $py tools/windows-g5/barge_in_bench.py --fixtures target/g5/kws-fixtures
    & $py tools/windows-g5/barge_in_bench.py --fixtures target/g5/kws-fixtures --stress

## Decision

Retain these as explicit development experiments, not production paths. G5 remains blocked by stop latency, live speech/echo handling, active task quiescence, privacy review, and G1 dependency. Do not weaken or recast the frozen metrics.
