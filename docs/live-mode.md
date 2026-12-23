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
words that name a control decide. Text on the screen never changes any of this. A password field is
never offered to the model.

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
2. In **Task**, choose a window or page under **Scope**. With neither, name an application to open.
3. Turn on **Model fallback** and **Live**, and press **Run task**. Approve the one starting review.
4. Type what you want and press **Say**. New words correct what is under way. **Esc** stops at once.
5. For voice, connect in **Voice** while Live is on. Finished sentences start work immediately.

| Setting | Variable |
|---|---|
| Live model, same endpoint as planning | `OPENDIVE_LIVE_MODEL` |
| Live thinking | `OPENDIVE_LIVE_EFFORT` |
| Prices for the cost estimate, dollars per million tokens: input,output | `OPENDIVE_LIVE_PRICES` |
| Model calls per instruction (default 30) | `OPENDIVE_LIVE_CALL_LIMIT` |

## Known limits

- Windows controls: text fields, check boxes, selectable items, buttons, labels and one document per window.
  Menus, links, grids and drop-down lists in desktop applications are not offered yet.
- Document text is limited to 2,048 characters for desktop writes.
- Pages open in a separate browser without the user's sign-ins. Public sites are anonymous.
- A voice connection lasts five minutes and is then started again by hand.
- There is no picture fallback in Live. A control the system cannot name cannot be used.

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
