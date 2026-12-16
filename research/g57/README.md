# G5.7 — pretrained DTLN-AEC development evaluation

Use the unmodified 128-unit model at upstream 9d24e128b4f409db18227b8babb343016625921f (MIT reference implementation, ICASSP 2021). Selected before running as the smallest published variant for CPU feasibility; no training or model search. Adapter retains recurrent state per session and uses 512-sample frames / 128-sample hops, with no offline delay compensation or post-hoc normalization. Output is scored on the emission clock. Prefix and session-reset tests precede replay. Archived sparse and WebRTC references are reused and exact mic hashes verified.

Compare frozen RMS and sparse detectors on the same 360 retired recordings. Require timely stops >=86, ordinary >=89 and false pauses <=29, with at least one strict improvement. Report all strata, misses and premature triggers. No independent holdout or G5 promotion on these numbers. The result does not measure physical hardware, semantic recognition, wall-clock streaming or safety qualification. No personal microphone or computer use.

Source: https://github.com/breizhn/DTLN-aec/tree/9d24e128b4f409db18227b8babb343016625921f
