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

## 3 · Next step

Real models, synthetic 1280 × 800 screens. Answers, pictures and checker fixed at fef57dc. One initial image plus identical text and tools. A point must land inside the target. A name call needs a named target and the correct ID. The screen layouts are simpler than real apps.

| Model | Right | Unnamed hits | Median s | Slowest s | Reported total tokens |
|---|---:|---:|---:|---:|---:|
| 4 Live MINIMAL | 16/20 | 4/6 | 2.78 | 3.99 | 226,610 |
| 3.5 Flash-Lite LOW | 14/20 | 1/6 | 2.55 | 11.88 | 36,255 |
| 3.5 Flash-Lite MEDIUM | 15/20 | 1/6 | 1.74 | 5.90 | 38,651 |

Live used a fresh connection and a one-second frame interval included in the timing. Live totals are the last reported usage per session including tool acknowledgments. Flash-Lite reports one generation per screen. These totals have different scopes. The checker counted Return as a miss for Enter on screen 12, unchanged. The first Live session stopped locally before sending the prompt because the voice helper caps feedback at 256 characters. The same prompt then went through realtimeInput directly.

3.8 Flash LOW returned no answer on screen 1 with waits of 60, 60 and 150 seconds. Unscored, cause unknown. No paid setup. Stage 3 used 21 Live session attempts, 40 Flash-Lite and 3 Flash requests. Only design A qualified.

## 4 · Live only

Design A qualified. No other model qualified, so no five-task comparison. Real Live read a synthetic tool-response picture correctly on the second of two probes. In a fresh Chrome window it entered the requested 14 characters without submitting. The local field value matched. A final acknowledgement was needed to collect usage, verified in one more synthetic Live session. Two scripted checks gave no action for no tool and a stale frame. Four real Live sessions in this stage, 40 Live session attempts overall so far.

Run `python -B one_brain/agent.py Chrome "Focus the address bar"` or use Code, Edge or Paint. For microphone input replace the goal with `--voice`. Voice is untested. F8 or moving the mouse halts input. The command opens a new test window and requests its closure afterwards. Use disposable data only. The scope is deliberately limited to these test windows. Shortcuts that could access other files, tabs or the clipboard are restricted. Risk detection is incomplete and relies on visible names. This build is unsuitable for real accounts or sensitive data.
