# Audit of Live mode

Audited version: `39349de`. Nine areas, each by a fresh agent that did not write the code. A different agent then tried to disprove
each finding with its own words and its own controls. Everything ran with a **scripted model** that may answer anything, so the findings
show what OpenDive does not prevent, not how often a real model makes the mistake. No real model, voice, bank or picture upload was used.

Status: the audit is complete. The first round of fixes is in `5d36d62`. Three fresh agents checked it on 2026-12-24 and found that the
first version of the rules for asking still took any mention of a name for permission, and three regressions. The second round fixes
those. What is fixed and what is left is kept in `docs/live-progress.md`. The table below is the audit as it was found.
The 155 window cases that passed before this audit did not show any of these problems.

A later list of 163 findings by another reviewer is sorted in `docs/live-progress.md` (2026-12-26).

## Serious, confirmed

| ID | What can happen | Cause |
|---|---|---|
| B1 | After any "undo that" the bar and main window freeze and no longer show questions. Needs no model mistake | `tools/operator_app.py` `live_event`, `poll`; the undo events lack fields |
| B2, G6 | A half-done request is called verified ("... do not change Title and submit the form"). A correct model is enough. Careful mode shares it, and did so before Live | `wording::account`, early end in `live.rs` |
| C1, C2, H3, D10 | Typed "stop" does not stop. Spoken "no" without a question is dropped. "stop stop" is a correction | `live_bar.py` `type`, `operator_app.py` `heard`, `voice_live.py` |
| A1 | "don't press anything", "without saving", Telugu negatives and others are lost | `wording.rs`, `forbids` |
| A2, H10 | Weighty buttons under other names are pressed without a question (Refund, Transmit, hidden characters) | closed word list, unknown means harmless |
| A3 | Grave questions are answered without asking | `grave_question`, `AGREEING` |
| A4 | A decision is used on a screen that has changed since | no look before acting; no new judgement after a yes |
| A5 | The bar can hide a step that the yes covers | `plain_question` |
| A6 | Existing text that the user never mentioned is changed | `only_field`, `contains` |
| A8, H9 | Text to be written, or a word that sounds alike, counts as permission for a control | `wording::names` |
| A11 | Script and program files are opened without a question | `starts_program` |
| H1, H4, A7 | One yes covers other steps, the opposite direction and later instructions | `condition_met`, `session.allowed` |
| C3 | After "no, don't do that" or "put it in Reference instead" the old step may still be done | `permit` |
| C4 | Text is emptied by writing a blank or a dot, also after a No | only the empty string is tested |
| C9 | A press that was already done can be repeated without a question | repeat guard only when the whole request is complete |
| D1 | Live follows into another Store application and acts there | `look`: all share one host process |
| E1, E2, N1 | A box captioned PIN or code is sent when Windows gives it no real name, when a code is split over boxes, or when its content looks like a caption | `private`, technical id used as a name |
| E3 | Common names for secrets are missed (Password1, PIN2, Passkey) | `secret` |
| E4, E5 | A private value appears in the Enter question or in an answer, and is then sent | privacy decided anew in each place |
| H6, B7 | A wrong answer, or a crash, when the screen changes while the model answers | old positions on the new screen |
| B3 | Kind, number and order of steps are not compared with the request (5 becomes 15; replace reversed) | `reading` |
| B4 | "Verified" although the window shows "Upload failed" | any change counts as success of a press |
| B5 | Right text in the wrong window is verified | only the last window is compared |
| B6, C6, H2 | Undo takes back an older instruction and says it matched | changes are not remembered after an error or an unseen press |
| B8 | An addition or replacement that the program took back is still verified | final look skips them |
| F1 | In classic and rich text boxes, closing the window after Live wrote asks nothing: that text, and the user's own unsaved words, are lost | the "modified" mark is cleared (`windows_uia.cpp:551`, `:2048`) |
| F15 | A step that OpenDive itself refused counts as seen, and the request as verified, if anything else changed on screen | the result of `act` is ignored (`live.rs`, `watch`) |

## Medium, confirmed

| ID | What can happen |
|---|---|
| A9 | Another option than the one said is chosen |
| A10 | Enter without a question in fields such as "Email address"; "Open Flipkart" may go to another ending |
| A12 | The question for public sites never appears in a desktop browser |
| A13 | A visited window with a longer title wins over the program that was named |
| B9, B10, B11, B12 | "Nothing was changed" after a press without visible effect; an answer hides a failed part or its section; the bar cuts warnings |
| C7, H7, A14 | Work goes on after No. The owner's rule is "No means stop" |
| C10, C11, C12 | New words are missed while a pictured button is located; voice acts on half sentences; No to opening is asked again |
| D2 | A title that turns to banking does not stop the rest of the same reply, or undo |
| D4, E8, H5, F11 | "Always" is offered for consoles, Control Panel and payment windows that are not recognised; Windows Security switches do not ask |
| D5, D6 | After No to one program Live stays stuck on it; one very long window title anywhere stops Live |
| E6, E7, E10 | `find` can test a private box; choices of a private list are sent; the microphone stays open some seconds after Stop during a reconnect |
| H8 | "Undo everything" undoes one instruction |
| F2, F3, F7 | Menu entries with a shortcut key (Save As) are missing; "turn on" switches a checked entry off; tree entries cannot be opened |
| F4 | A reply with several steps and `done` ends the task after the first when the screen changed |
| F5, F6 | A step that closes the window ends as an error and the session is then dead; minimised Store programs cannot be used |
| F8, F9 | The name box for a renamed or new file is hidden; the step after a web drop-down fails once and stays "not verified" |
| F10 | The keyboard is taken from the program where the user types and not given back |
| G1, G2 | Careful mode, regressions: a Telugu question fails if another label sounds alike; Telugu "only" is refused |
| N4 | Adding to a rich text box starts a new line |

## Minor, confirmed

F12, F13, F14, F16, F17, F18, G3, G4, N5 (a rename in a classic list is typed but not confirmed), B13, C8, C13, C14, D3, D7 (a broken list file keeps the program from starting), D8, D9, E9, H11 to H17, N2 (postal PIN code is hidden),
N3 ("Never" as a value is read as a prohibition).

## Not confirmed, or only in part

- C5: a late spoken "yes" could answer a newer question. The code allows it; whether the real service ever sends that order is unproven.
- E7: a table row named "Password" is sent, but only boxes are promised. B8: a change 0.6 s after the end is not a fair defect.
- E5: one of the first auditor's two examples came from the test itself.

## Speed and cost, measured by one agent, not yet checked by a second

- With a 2.3 s model, one field takes about 2.5 s, of which 2.3 s is the model. Real calls so far: median 2.2 s, one in ten above 8.3 s.
- **I1, medium:** a classic list with 9,000 rows keeps Live from starting; 1,500 rows cost 3 s for each look.
- **I2, medium:** in a freshly opened browser the page is missing from the first call. If the model then names a control that is not there,
  the screen is not read again and the task fails (10 of 10 runs).
- **I3, I4, minor:** one more call after a No; steps get slower the further down a control is in large classic windows.
- A new look right before acting, which several fixes need, costs 25 to 80 ms in small windows and about 1.1 s with 200 classic controls.
- Largest safe savings: reading classic drop-downs directly (2 s each), fewer calls, and visible rows only. Sending each slow request twice
  would help most with slow replies, but uses almost half as many calls again, which does not suit the free plan.

## For the owner to decide

- G5: *Permit screenshot uploads* now stays on after a restart; before it was off at every start. Every upload is still asked about.

## What held

The stop event at every moment tried (under 50 ms, nothing done afterwards); old, doubled and forged answers; real password controls;
an invented API key; an edited list of allowed programs; the exact step that was refused; a model that only claims to be done;
one engine for both modes; the same results in Careful mode as before Live in 337 comparison runs.

## Second check of the fixes, 2026-12-26 (three fresh agents, commit `4c78c51`)

Each finding came with a run that shows it. The lead repeated them on the fixed program. "Fixed" means that the same run now ends well.

| ID | Weight | What could happen | State |
|---|---|---|---|
| R1 | serious | "Pause Backup", "Backup disable chey" turned the switch on, "Resume Backup" off | fixed, both toolkits |
| R2 | serious | "Do nothing", "Refresh later", "turn it off" during a task: older steps went on | fixed, both toolkits |
| R3 | serious | "The button next to Refresh", "remind me to press Refresh", "on Monday" pressed Refresh | fixed, both toolkits |
| R4, R5 | serious | Any order allowed adding text to the only box; "Clear all", "Cut row" without a question | fixed, both toolkits |
| W1, W2 | serious | A replacement damaged text with Unix or Mac line ends; long Windows Forms boxes were written in the middle | fixed: Notepad, forms, rich boxes |
| W3 | serious | "Open Budget" wrote in "Budget holidays" or "Budget - old" | fixed: Notepad, Explorer |
| W4 | serious | A step chosen for one browser tab was done in another | fixed: Chrome, Edge |
| W5 | serious | The automatic Enter after a new name could press the default button of a form | fixed: list, tree |
| T1, T2 | serious | "Done" for a pattern box that kept its old value; "Undone" with a selection left | fixed, T1 in Careful mode as well |
| P1 | serious | Passwords and codes that the words around them give away were sent | fixed for the forms found |
| R6 to R9, T3, P2, W6, C1 | medium | Mixed words, prices in small windows, headings, hidden order codes, minimised Calculator, silent changes in Careful mode | fixed |
| R10 | medium | Needless questions | partly: 18 of 118 on the old list |
| W7 | medium | The user's own window is taken over right after a press | partly: not after the step is over and the user typed or clicked. Not tried with a person |
| W8, W9 | medium | Late windows are not followed; renaming while the user types elsewhere | open, reported truthfully |

## Third and last check, 2026-12-26 (two fresh agents, commit `3630862`)

The examples of the second round held. New sentences and programs of the same kinds did not, so the third round found serious faults again.
The rule was turned around where it could be: words around an order that take it back, or that are not known as "go on", lead to a question.
The lead repeated the agents' own runs after the fixes. **No fourth agent has checked these fixes**: three rounds was the limit.

| ID | Weight | What could happen | State |
|---|---|---|---|
| S1 | serious | "Pause Backup" said during "turn Backup on": the old order won | fixed, both toolkits |
| S2 | serious | "Press Refresh but not yet", "I mean Export", "tomorrow", "vaddu" in the same request were ignored | fixed, both toolkits |
| S3 | serious | "Don't change anything, just press Refresh" still let a wrong model step fill an empty box | fixed, both toolkits |
| S4 | serious | "Print ayyinda" (has it printed?) pressed Print | fixed, both toolkits |
| S5 | serious | "Thanks, that is all", "ok hang on", "55 is wrong" during a task counted as "go on" | fixed, both toolkits |
| S6 | serious | "Verified" for a window that says "Connecting to Oslo" | fixed. Fewer results are called verified now |
| S7 | serious | More forms of saying a password or code were sent | fixed for the forms found; "Password – Tiger" is still sent |
| F1 | serious | The named document could not be opened, and the text was added to another one | asks now: Notepad, both toolkits |
| F2 | serious | Rich boxes that cannot undo lost formatting and pictures | fixed |
| F3 | serious | In a rich box with a picture the wrong words were replaced | refused now, nothing is changed |
| F4 | medium | Boxes with a length limit kept half of a text | refused now, nothing is changed; also in Careful mode |
| F5 | medium | The place where the user types in the same box was moved | put back. Not tried with a person |
| F6 | medium | "Open Budget" went to "Budget holidays" if only that was open | asks before the first change |
| F7 | medium | Boxes that change their own text were set back | the text stays, reported as not certain |
| M1 | medium | Needless questions, most in Telugu-English | 79 of 198 of the agent's list before, 30 after; the everyday list is still 18 of 118 |
| M2 | medium | "Week 1" to "Week 4", booking and employee codes were hidden | fixed |
