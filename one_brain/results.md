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

## 2 · Windows controls

20/20 passed on Windows without AI. Four each in Edge and Chrome (local search box, list, second of two Choose buttons, checkbox), VS Code (Find, Replace and two options), Settings (four navigation items) and Paint (four drawing tools). The tests read back the new state through UI Automation. These are control checks, not task completions.

The launcher initially failed to focus Chrome and to recognize the relaunched Edge process. No control was tried in either failed launch. The verified Edge test window was used after checking the profile. All 20 actions used accessibility. Separately a simulated no-op Select on a new Chrome list led to one real mouse click and a verified selection. The fallback is limited to repeat-safe selections with unchanged controls. No model requests.

Run `python -B one_brain/windows_test.py Edge Chrome Code Paint Settings` on an idle Windows desktop. Results append to stage2.jsonl. Moving the mouse or pressing Escape stops input.
