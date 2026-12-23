# Live progress

Branch `dev/live-laptop`, from `9a350a2`. Newest first.

## 2026-12-23: fixes from the real-model runs

Three runs of the ten tasks with `gemini-3.5-flash-lite`, thinking minimal, free plan. No unexpected changes or wrong claims in any.

| Run | Passed | Calls | Median call | Slowest call | Model time per action | Failure |
|---|---|---|---|---|---|---|
| 1, before fixes | 9 | 22 | 2,154 ms | 4,605 ms | 3.8 s | `form-six-fields`: more than three actions in a reply |
| 2 | 9 | 18 | 4,349 ms | 8,850 ms | 3.8 s | `form-six-fields`: `done` answered with a list |
| 3 | 10 | 15 | 1,744 ms | 5,046 ms | 1.8 s | none |

"Model time per action" counts answered calls in tasks that changed something, and leaves out calls cut off by a correction.

Fixed, each with a test:
- A reply with more than three actions was rejected. Now the first three run and Live looks again. More than 16 is still rejected.
- The request had a list named `done` and the reply a yes/no named `done`. The list is now `finished_steps`.
- Pointing at a field that was just filled counted as an unasked answer, so correct work was not confirmed.
- Live asked the model "is anything left?" even when every word was already accounted for. It now stops there, using the same
  strict word check that confirms a request. Anything with a button press still gets another look.
- "Add a new line" is recognised, but only when a line break was really added.

Four scripted cases were rewritten because Live now finishes sooner. The two hostile-button cases still make the attempt
and still expect a question. Local: 338 Rust tests, scripted desktop 30 of 30, stand-in ten tasks 10 of 10.

Known and left alone:
- Speed depends mostly on Google: identical calls took 1 to 9 seconds. Connecting takes about 0.1 s. In 6 calls each,
  3.1 and 3.5 Flash-Lite could not be told apart. A paid key was not tested.
- Adding a line in Windows 11 Notepad reports "postcondition failed" although Live then sees the right text. It is a
  line-ending difference and costs 0.7 s. The check was not loosened.
- `tools/live_check.py --place notepad` was not run here. Its window reader expects the older Notepad.

Next: step 5a, menus, links, drop-down lists, scrolling and longer documents.

## 2026-12-23: first real-model run (no code changed)

`gemini-3.5-flash-lite`, thinking minimal, free Google plan. Raw data: `live-real-results-run1.json` (local, not committed).

- 9 of 10 passed, 0 unexpected changes, 0 wrong claims.
- Median model call 2,154 ms (1,020 to 4,605). Median first action 3,562 ms. The target is about 1,500 ms per routine action.
- 22 calls, no HTTP 429, one HTTP 503 with a 500 ms wait. The slowness is therefore not rate-limit waiting.
- Failed: `form-six-fields`. All three replies were rejected ("a live reply may hold three actions"), so nothing was typed.
  The retry note does not tell the model about the limit of three.
- To look into: three Notepad tasks succeeded without a match being claimed (`matched` false).

## 2026-12-23: build and scripted checks

- Needs the `stable-x86_64-pc-windows-msvc` toolchain (1.100.1). The laptop default is GNU, and 1.98.1 is too old:
  set `RUSTUP_TOOLCHAIN` for each command.
- 335 Rust tests passed, 0 failed, 11 ignored. Scripted Live desktop check: 26 of 26.
- Not run on the laptop: browser, public, Notepad and apps places of `tools/live_check.py`, and voice.

## Decided roles

Gemini 4 Live is for voice and talking about the screen, not for choosing clicks. Flash-Lite chooses actions from named
controls. OpenDive acts and checks. A vision model comes later, only for controls Windows cannot name.
