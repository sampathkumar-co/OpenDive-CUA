# Live mode (experimental)

Live is for a person who is watching. It looks at the selected page or window, chooses one to three
actions, does them, looks again and continues. Careful mode is unchanged and stays the default.

| | Careful | Live |
|---|---|---|
| Plans | the whole request first | the next one to three actions |
| Asks | for each destination, plan and change, as configured | once to start, then only for the cases below |
| Correction | cancel and start again | type or say it; the next step uses the new words |
| Result | verified requirement by requirement | every change is read back; the request itself is called matched only when its words account for every step |

Both use the same brokers, target checks, step verification, cancellation and model budgets.
Live has no code for any particular application.

## What Live asks about

**Once for each program: "Start Live here?"** Nothing a program shows is sent anywhere before the answer.
*Allow this time* lasts until Live ends. *Always allow this app* is remembered until you remove it under
**Models & privacy**. It is never offered for command windows, programs that run other programs, password
managers, Windows settings and security, or a window whose title speaks of banking, payments or passwords.
A program is recognised by its package identity or full path. The list is signed with a secret kept in
Credential Manager, so text written into the file adds nothing.

**Then what you say covers the ordinary steps it takes**: menus, lists, tabs, links, ordinary buttons, empty
fields. Live still asks before:

- anything whose name suggests sending, spending, submitting, publishing, removing, installing, signing in or sharing
- Close, Exit, Print and Download, unless you said so yourself
- Yes, OK or Continue, when the question it answers is about one of these, or cannot be read
- replacing or adding to existing text you did not mention, or emptying a field
- a switch or a drop-down list you did not mention, and any setting of Windows itself
- opening an entry that is a program, a script or a shortcut
- a button without a readable name, one in a script that cannot be judged and was not mentioned, or one that did nothing the first time
- typing text that is not in your words on a public site
- a request that depends on a condition, or when two things could be meant
- anything not mentioned, when you limited the request ("only", "nothing else")

Questions of one reply are put together into one. They appear in the bar, never as a pop-up. New words cancel
the question. **No** ends the task; Live does not look for another way.

Live refuses to change a control that the words protect, or to turn it the opposite way. The latest
words that name a control decide. Text on the screen never changes any of this.

**Private boxes.** Password boxes are not read. What stands in a box whose name suggests a password, PIN,
one-time code, CVV or key is not sent; the model is only told that it is private. This goes by the name of
the box. A secret written into an ordinary note or message is sent like any other text there.

The button check goes by names. A button with a harmless name that sends something is pressed without
a question only if the user named it.

## Using it (Windows)

### Start it

Open **OpenDive Live** from the Start menu, or run `python operator_app.py opendive.exe --live`.
The small bar opens on top with Live on and your saved settings. The main window waits in the
taskbar, and **☰** on the bar opens it. Type what you want in the bar and name the application, or
press **Talk**. Opening it starts no task, sends nothing and leaves the microphone off. Live still
asks before it uses an application, unless you chose to always allow that one.

If the model, endpoint or key is missing, the main window opens at **Models & privacy** and says
what to enter. The bar appears when it is saved. Opening OpenDive Live again brings back the copy
that is already open. To close it, close the main window. [Windows setup](windows-setup.md) shows
how to make a shortcut without the installer.

### Step by step

1. In **Models & privacy**, enter a planning endpoint and model, save, then save the key under
   *Planning gateway*. *Live model* can name a faster model at the same endpoint.
2. Turn on **Model fallback** and **Live**. A window or page can be chosen under **Scope**. Otherwise say
   which application you mean.
3. Type in the small bar, or press **Talk** (or its shortcut, shown on the button) and speak. New words
   correct what is under way. **Stop**, its shortcut, **Esc** or the word "stop" stops at once.
4. Say **yes** or **no** to a question, or click. Only a click can choose *Always allow this app*.

**Voice** goes to Gemini 4 Live, in English or Telugu mixed with English. Words are carried out only once a
sentence is finished. If the connection breaks you are asked to say it again; nothing is repeated. It ends
after 90 seconds of silence. A saved Google planning key is used when no voice key is saved.

**Follow-ups.** "Do the same in Excel" uses your earlier words. "Undo that" puts back text, switches and
choices exactly as they were, one instruction at a time. It says what cannot be undone, such as a button
that was pressed, and leaves alone what was changed since.

**Buttons that Windows cannot name.** Some programs draw their own buttons. If you name one, Live asks before
it takes the first picture of that window. The words on the button are looked for on this computer. If they are
not there, and *Permit screenshot uploads* is on under **Models & privacy** with a Google planning model, the same
question also covers sending a picture of that window to Google to find an icon. A place found that way is checked
by a closer look, and always asked about before it is pressed. Two that look alike are refused. A visible change
afterwards is reported as a change, never as success. Pictures are not saved. They are never sent from a window
about banking, payments or passwords, and Store applications are not covered.

**More than one application.** Name them. Live turns to a window that is open, or opens the program from
the Start menu, and each program is allowed once. If several windows of a program are open, say part of
the title. The window it works in is brought to the front; your keyboard stays where you are typing.
Values it needs elsewhere are carried along in the session and sent to the same model.

| Setting | Variable |
|---|---|
| Live model, same endpoint as planning | `OPENDIVE_LIVE_MODEL` |
| Live thinking | `OPENDIVE_LIVE_EFFORT` |
| Prices for the cost estimate, dollars per million tokens: input,output | `OPENDIVE_LIVE_PRICES` |
| Model calls per instruction (default 30) | `OPENDIVE_LIVE_CALL_LIMIT` |

## Known limits

- Long documents are read up to 30,000 characters. Text that was only partly read is never replaced.
- Links in WinForms programs have no identity for Windows, and equal entries of a WPF list look like one.
- Pages opened under **Scope** run in a separate browser without your sign-ins.
- After an approved Delete, the program's own confirmation is asked about as well.
- Undo cannot take back a pressed button, a sent message or a deleted file.
- A page or program that Windows accessibility cannot see is not usable, except for buttons as described above.

## Measuring it with your own model

Save the endpoint, model and key in OpenDive, close Notepad, then run this in the OpenDive folder:

```powershell
python live_real.py opendive.exe
```

It runs ten small tasks in windows it opens itself and writes `live-real-results.json`: success, every model
call in milliseconds, retry waits, provider errors, tokens and estimated cost. The key is never written.

## Checks

`tools/live_check.py` runs `tools/live_cases.json` with a scripted planner and an outside witness.
`--compare` runs the same tasks in Careful with the same pause for each model reply.
`tools/test_live_workbench.py` drives the real Workbench window on Windows.
The scripted planner says nothing about how well or how fast a hosted model chooses.
