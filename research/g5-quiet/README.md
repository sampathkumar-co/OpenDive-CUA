# G5 quiet speech pause experiment

Development evidence only. No audio device, recognizer, live action or network capture. The experimental detector is opt-in and does not emit a STOP command. A confirmed interruption requires speech identification and independently observed quiescence. G1 review and all contract requirements remain in force.

## Reproduce

From the repository root with FFmpeg 7.1.6 (Flite enabled) and NumPy 2.3.5:

    python tools/windows-g5/flite_fixtures.py
    python tools/windows-g5/barge_in_bench.py --fixtures flite-fixtures --sparse --sensitive --speech-gain .25 --random-room --room-seed 863201 --noise-seed 863308
    python tools/windows-g5/nonvoice.py

Remove --sensitive to run the original sparse fit. The new route skips additional fits below 0.009 residual RMS, checks for persistent energy in a 1 kHz band over a five-frame window and accepts two strong voiced frames. Tone concentration and spectral flatness screen noise. A pause latches and never authorizes an action. Sensitivity to other backgrounds, level changes and real speakers remains unmeasured.

## Matched comparison

Each room seed yields 12 trials each for stop phrases, ordinary speech and echo alone. A timely pause requires a detection in [0,250] ms relative to the first sample above 0.018 after applying gain. This threshold can be later than actual speech onset. Negative lags fail. Echo alone must never trigger. Ordinary speech is meant to pause playback. All 120 stop trials in each comparison arm produced a detection, so the nearest-rank p95 below includes late trials.

- comparison and frozen in quiet.csv use 10 new seeds 863201 + 137*i for i=0..9 and noise seed room+107, with the detector frozen before testing. Same three synthesized voices, phrases and simulation model as development. These are new acoustic draws, not independent speaker validation.
- Original sparse mode: 83/120 stop phrases in time, p95 453.938 ms. Sensitive: 116/120, p95 185.750 ms. Both had 120/120 ordinary pauses and zero false pauses in 120 echo-only trials. All four late sensitive trials used voice 1 case 1 (cancel task), at 274, 283.25, 254.5 and 363.5 ms.
- tuned2 covers 20 development seeds 384116 + 137*i, noise seed room+107. 236/240 timely stop pauses, 240/240 ordinary pauses and 240/240 correct echo negatives. The new subset repeats earlier development seeds with fixed noise seed 55151215. Seed 998142 still had a late cancel task.
- A faster preliminary variant passed the 20 development rooms but falsely paused on all 30 tones, noise steps and high-frequency noise bursts. The revised route passed all 50 synthetic non-speech checks, including stationary background and single impulses. These are regression examples, not a general false-positive rate.
- The offline timing uses audio position. max_cpu_ms is elapsed frame processing time including scheduling. The CI checks retain all original cases and add seed 402096 at quiet gain and the 50 non-speech cases. Full failures are retained here.
- Paced replay with --paced, seed 402096 and default noise seed ran alongside other benchmarks. All 36 checks passed with 201.142 ms p95 on 12 stop phrases. 24 frame deadlines missed across 36 checks. Scheduling stalls remain a limitation.
