# F1–F16 closure

Branch `dev/audit-remediation`, from `76e2f463398ca7cd295df0579b5419c6d6f828fe`. A finding is marked closed only if the audited failure no longer happens when the released program runs the same request. Planner replies in these runs are scripted, so they test the product and not a model.

| ID | Defect | Now | Reproduced again by |
| --- | --- | --- | --- |
| F1, F9 | Conditions dropped, or stale by the time of the change | Closed for files, pages and windows. The condition is read again right before every change it governs | `cond-*`, `tide-*`, `file-guard-*`, `harbour-condition-*` |
| F2 | Opposite direction, protected control, or a value in the wrong field | Closed. Refused before any change, with one corrected attempt | audit controls, `harbour-opposite`, `harbour-protected`, seeded damaged plans |
| F3, F4 | Part of a request skipped but reported as done | Closed. Every word is explained by a change, or judged once by `coverage_review`, which can only call it background | audit controls, `*-unclear-words-*`, seeded damaged plans |
| F5 | A stopped task left the store locked | Closed. The operating system releases the lock | killed with INT, TERM and KILL on Linux; store tests on both systems |
| F6 | One 429, 5xx or lost connection ended the task; a rerun repeated work | Closed. Bounded retries. A rerun keeps finished files and fields, and warns before repeating a press | `*-503`, `resume-*`, `kennel-interrupted-then-again`, `workspace_planning_retry_regression.py` |
| F7 | Local test pages only | Closed for anonymous use of one public site at a time. Sign-in stays with the user | `test_site_session.py`, `public_site_ledger.json` on a real site |
| F8 | Ordinary page controls not found; no native buttons | Closed for the audited structures. See limits | `page-*`, `kennel-*`, `notes-*`, `portal-*`, `harbour-press-*` |
| F10 | Too many approvals | Closed. One approval for an ordinary task under `objective`; `strict` unchanged | `kennel-*`, `harbour-*` |
| F11 | Ordinary wording and visible option names refused | Closed for the audited wordings | audit cases, seeded wordings |
| F12 | Plans learned before verification was reliable | Closed. Older plans are deleted when the store opens | `plan_memory` tests |
| F13 | Command line and voice used an older planner | Closed for `--cloud --intent` and `--voice-cloud`. Two read-only G6/G7 commands remain, see below | `cli_objective_regression.py`. Voice input was not run |
| F14 | A value the page later reverts was reported as done | Closed | `rota-value-reverts`, slow page in `test_site_session.py` |
| F15 | A slow reviewer lost the task after two minutes | Closed. 15 minutes for each review, one hour in total, with a clear message | timer tests; not waited out in real time |
| F16 | Tasks running side by side failed | Closed | six parallel tasks on one store, on Linux |

`tools/audit_ledger.json` holds the 94 audited cases unchanged. Seven of its 97 rows cannot pass as written, because their script only abstains, sends an invalid value, answers 429 for ever, or cannot observe a frame. `tools/remediation_ledger.json` has a corrected copy of each, and those pass.

## Retired and remaining paths

Retired: the `Cloud` and `VoiceCloud` planners with their prompts and worker requests, the command line's own plan cache, and the word lists of unsupported verbs.

Remaining on purpose:

- `skill agent` and `adaptive --trusted-workspace` keep their own read-only list and existence planning, because the G6 and G7 regressions are written against them
- `desktop-session`, `--trusted-desktop` and `--trusted-local-browser` run typed steps that a person or controller supplies
- `memory.rs` is used by the frozen benchmark, and its file helpers by newer code
- The page loop and the window loop follow the same steps in two files. They share planning, accounting, authorization and verification

The change adds code overall. It does not make the program smaller.

## Limits

- No hosted model has run this revision. The prompts for pages, windows and coverage are new, so earlier Flash-Lite results do not carry over
- Windows results come from hosted runners with a real WinForms application, not from a physical computer
- Accounting reads English. Other wording leads to a review or a refusal, not a guess
- Words that are not explained cost one extra model call, and a model can wrongly call one background
- Not supported: signing in, passwords, payments, uploads, downloads, dragging, Windows combo boxes that must be opened first, and windows with more than 192 controls
- A public site can change or block automated browsers

## For the independent evaluator

1. Use the executable whose SHA-256 is published with the candidate, and pass that hash with `--expect-binary-sha256`.
2. Bind the private ledger with `tools/evaluation_runner.py --sealed`. Its format has not changed for existing fields.
3. State `confirmation` in each case. `strict` is still the default, and `objective` is what Workbench now sends.
4. A provider profile needs no new settings. There is one new planning request, `coverage_review`. An objective may make up to 12 model calls, unless `OPENDIVE_OBJECTIVE_CALL_LIMIT` lowers that.
5. Record 429 and 5xx failures separately from product failures. Brief ones are now retried.
6. Start with fresh caches. Plans learned by earlier builds are deleted.

Milestone 1 is not declared complete. That is the evaluator's decision.
