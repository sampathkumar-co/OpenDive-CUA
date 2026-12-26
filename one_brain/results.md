# One brain

## 1 · Tool calls

Real gemini-4-live, 15 fresh sessions with the existing OpenDive setup. Five different generated button pictures per level, one text prompt each. No desktop access. The click was simulated. Only a structured click_name call with a nonempty name counted.

| Level | Calls | Exact pictured name | Eligible |
|---|---:|---:|---|
| MINIMAL | 5/5 | 0/5 | Yes |
| LOW | 1/5 | 0/5 | No |
| MEDIUM | 0/5 | 0/5 | No |

All LOW and MEDIUM sessions used NON_BLOCKING and reached IDLE. No result scheduling. No quota errors. MINIMAL passed the call test only. The images went immediately before text, and the log cannot establish whether Live processed them in time. Exact matches are a separate diagnostic.

Run with Python on Windows using `python -B one_brain/probe.py`. Sent trials in stage1.jsonl are skipped. Token fields are the last totals received, not a bill.
