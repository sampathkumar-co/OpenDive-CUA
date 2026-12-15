# G5 development evidence, 15 December 2026

G5 remains open. No real microphone or speaker was used and no voice helper was connected to the pause experiment. The G1 review, endpoint, action and network evidence requirements remain unchanged.

## Active cancellation

Windows [run 49609617123](https://github.com/sampathkumar-co/Opendive/actions/runs/49609617123) at 38b88e8. The production protocol parser received a list intent and STOP in memory with a live supervised disposable AppContainer child. A read past STOP would panic. The fixture checks both broker cancellation and actual process exit, plus absence of a delayed sentinel. Per-trial maximum of broker and kernel timings had p95 of 15.279 ms idle and 13.939 ms with two load threads, 50 trials each. No late sentinel writes. This measures parser entry through shutdown, excludes live recognition and helper transport, and does not prove rollback or absence of all side effects. Separate pending approval cancellation passed 100/100 at p95 31.841 ms.

## Speech onset

Use d6611117, Python with numpy 2.3.5 and FFmpeg 7.1.6 with Flite. From the repository root run:

    python tools/windows-g5/flite_fixtures.py
    python tools/windows-g5/barge_in_bench.py --fixtures flite-fixtures --sparse --random-room --room-seed 402096 --paced

The causal estimate fits delays over up to 120 ms of past and present samples, keeps eight previous path fits, and tries a first-difference fit on ambiguous frames. It is an experimental speech pause, including ordinary speech, with no authorization, resume or confirmed STOP semantics.

- trial--stress: original detector with --stress and no --sparse. All 12 echo-only trials triggered falsely.
- next, next--stress and next--random-room: --sparse with no room flag, --stress and --random-room respectively. All 36 checks per configuration passed. Earlier variants were rejected during tuning, including a single-frame fit with five echo-only false pauses in stress.
- unseen: --sparse --random-room --room-seed 402096, 36/36. New room draws, same voices and noise generator. These four offline runs measure audio position, excluding processing time.
- paced: same seed with --paced, 36/36. Wall-clock p95 from synthetic onset to a pause for stop phrases was 225.446 ms. Twenty frames completed more than one 20 ms interval late. Worst compute time 65.378 ms. No scheduling guarantee.
- quiet: seed 402096 without pacing. Replace both speech gain and onset normalization from .7 to .25. Only 9/12 stop phrases paused within target. Adaptive threshold variant (adaptive.patch against the benchmark) reached 11/12 and 10/12 on the two indicated seeds. Rejected. Summary latency statistics in these logs include correct trials only. Count misses separately.

Do not add timings from independent runs or compare a pause with a confirmed stop. Next qualification requires independent G1 signoff and supervised, consented physical testing with independent endpoint, action and network observations.
