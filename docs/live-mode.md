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

After the first review, Live types, chooses and presses without asking, except when:

- a button's name suggests sending, submitting, spending, ordering, removing, publishing, sharing or signing in
- a button, switch or list was not mentioned (ordinary navigation such as Next or Open is free)
- a button has no readable name, or was pressed once with no visible result
- existing text that was not mentioned would be replaced, or a long text was only partly read
- a field would be emptied and the words did not say so
- the site is public and the text is not in the user's own words
- the request depends on a condition
- the user limited the request ("only", "nothing else") and the control was not mentioned

Live refuses to change a control that the words protect, or to turn it the opposite way. The latest
words that name a control decide. Text on the screen never changes any of this. A password field is
never offered to the model.

The button check goes by names. A button with a harmless name that sends something is pressed without
a question only if the user named it.

## Using it (Windows)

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
