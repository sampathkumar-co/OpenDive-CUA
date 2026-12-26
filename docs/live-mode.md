# Live mode (experimental)

Live is for a person who is watching. It looks at the selected page or window, chooses one to three
actions, does them, looks again and continues. Careful mode is unchanged and stays the default.

| | Careful | Live |
|---|---|---|
| Plans | the whole request first | the next one to three actions, up to six for plain typing or a row of buttons |
| Asks | for each destination, plan and change, as configured | once to start, then only for the cases below |
| Correction | cancel and start again | type or say it; the next step uses the new words |
| Result | verified requirement by requirement | every change is read back; the request itself is called matched only when its words account for every step |

Both use the same brokers, target checks, step verification, cancellation and model budgets.
Live has no code for any particular application.

Once you have allowed Live, it connects to the chosen model during its first look, so that the first answer comes sooner.
That carries no key, none of your words and nothing from the screen.

## What Live asks about

**Once for each program: "Start Live here?"** Nothing a program shows is sent anywhere before the answer.
*Allow this time* lasts until Live ends. *Always allow this app* is remembered until you remove it under
**Models & privacy**. It is never offered for command windows, programs that run other programs, password
managers, Windows settings and security, or a window whose title speaks of banking, payments or passwords.
A program is recognised by its package identity or full path. The list is signed with a secret kept in
Credential Manager, so text written into the file adds nothing. The secret changes with every change of the list, so
an older copy of the file does not bring back a program you removed. A list that cannot be read allows nothing, and
OpenDive says so. The question shows the folder of a program that is not installed in the usual places.

**A name counts only where it stands in an order.** "Press Sort" is one. "What does Sort do?", "everything but Sort",
"Sort is off limits" and "press Sort in ten minutes" are not, and lead to a question if the model still tries it. A way of
saying it that Live does not know leads to a question as well, never to a press.

**If you type in another program meanwhile**, the keyboard stays with you. Before Live opens a menu, which would take
every key, it waits for a pause in your typing.

**Then what you ask for covers every ordinary step towards it.** Live sorts each step by what it does:

| What the step does | What Live does |
|---|---|
| Looks or moves around: menus, tabs, lists, links, selecting an entry, the browser's own pages, a search of a few plain words, a command that ends in "…" | goes on, never asks |
| Makes the change you asked for, also if the program calls it something else, and also a setting of Windows | does it |
| Sends, pays, submits, publishes, removes, overwrites, installs, signs in, shares, closes, or makes a lasting change you did not ask for | asks once |
| Something you said not to touch | refuses |
| Cannot be judged: no readable name, or a button of a web page that has nothing to do with your words | asks |

It decides from the kind of control, where it stands, what you asked for and what it did before. The program knows many
words such as "send", "delete" or "sync", but they only ever add a question. So does the model: it may warn that a step cannot
be taken back, and it can never lift a question. Neither can text on the screen: a button that the screen tells the reader to press is asked about.

"Looks around" lifts only the question about things you did not mention. What you limited, left out or made depend on something
stays as you said it. A button you did not mention is pressed only if every word of its name is a known place or thing in
programs, such as "Colour palette" or "Settings". "Harmony", or a word in a language it cannot judge, is asked about. A setting counts
as asked for only if you said so in all its telling words: "notifications for Priya" does not share your location with Priya.

Live also still asks before:

- turning off something that protects the computer, such as a firewall, even if you asked for it
- replacing or adding to existing text you did not mention, or emptying a field
- Yes, OK or Continue, when the question it answers is about one of these, or cannot be read
- opening an entry that is a program, a script or a shortcut
- searching with words that were read off the screen, with numbers you did not say, or an address you did not name
- typing text that is not in your words on a public site
- a change that depends on a condition, or two entries of one name in the same list
- any change not mentioned, when you limited the request ("only", "nothing else", "don't touch the rest", also in Telugu)
- the same button once more for one request, unless you asked for that

**Finding the way.** Live uses, in this order: the window you are in, what you said, routes that worked before, and what the model
knows about common programs. The route and the place it is at stand in the bar. If something else comes up than expected,
it goes back and tries another way, three times at most. If a program cannot do what you ask, Live says so and changes nothing.

**Learned routes** hold the name of the program and the names of its buttons, in order: no words of yours, no names of files,
pages or people. They are hints only, and every step on them is judged like any other. *Forget learned routes* under **Models & privacy** removes them.

A yes covers exactly the steps in the question, once.

Questions of one reply are put together into one. They appear in the bar, never as a pop-up, and every step that a
yes covers is listed. Long texts are shortened one by one, and it is shown that they are. If a question does not fit
into the bar, the bar says so and only the main window takes a yes. New words cancel the question. **No** ends the
task; Live does not look for another way.

**Stop, no and yes are read the same way, typed or spoken**, in English, Telugu and a mix, also repeated or with small
words around them ("ok stop", "no no", "vaddu, aapu"). *Stop* stops everything at once. *No* answers the open
question. Without a question it ends what is under way, and Live stays on; if the instruction has not ended after three
seconds, all of Live is stopped. *Yes* only answers a question that was on screen before you began to speak or type.
Words that name something are an instruction: "stop the timer", "no, put blue 9 in Note", "yes, and also turn Hold on".
In doubt it is a stop, and never a yes.

Live refuses to change a control that the words protect, or to turn it the opposite way. The latest
words that name a control decide. Text on the screen never changes any of this.

**Private boxes.** Password boxes are not read. What stands in a box whose name suggests a password, PIN,
one-time code, CVV or key is not sent; the model is only told that it is private. This goes by the name of
the box, or the caption before it if it has none, and also covers table rows of that name. A secret written into an ordinary note or message is sent like any other text there. On Google's free plan,
Google may use what is sent to improve its products.
In window titles, names of controls, choices and rows, a code or password that the words around it give away
("Code 839201", "Your password is ...") is sent as "(private)". One that nothing gives away cannot be recognised.

What a button does is not visible from outside. In a program on this computer, a button named after a place or a thing is
pressed without a question. One that sends something under such a name would not be noticed. On web pages such a button is asked about.
A link with a name in another language written in plain letters is followed like any link.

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
   correct what is under way. **Stop**, its shortcut, **Esc** in the bar or the main window, or the word "stop" stops at once.
   The engine gets 0.4 seconds to close menus it opened and does no further step.
4. Say **yes** or **no** to a question, or click. Only a click can choose *Always allow this app*.
   The result starts with how it went: *Done*, *Not verified*, *Please check*, *Stopped* or *Nothing was changed*.
5. Switching **Live** off hides the bar and frees its shortcuts, once no Live session runs. **Talk** does not switch it on again.

**Voice** goes to Gemini 4 Live, in English or Telugu mixed with English. Words are carried out only once a
sentence is finished and was heard to its end. A sentence of more than 15 seconds, or one whose words did not all
arrive, is not carried out, and you are asked to say it again; only a stop or a no in it still counts. If the connection breaks
you are asked to say it again; nothing is repeated. It ends after 90 seconds of silence. A saved Google planning key
is used when no voice key is saved. Questions and answers from the screen are read aloud by Windows. That you allowed
voice is remembered until you press *Ask again before voice is used with Live*.

**The microphone is closed at times.** While the button does not say *Listening* or *Hearing you*, nothing you say is heard. That is so while the
provider answers (up to 20 seconds), while OpenDive speaks (without a headset), and while it connects. Then **press Stop** or its
shortcut, or type "stop". Stop also closes the microphone at once, and nothing more is sent.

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
the title. The window it works in is brought to the front; the keyboard goes back to the program you were in when Live is done, unless you
used it meanwhile.
Values it needs elsewhere are carried along in the session and sent to the same model.

| Setting | Variable |
|---|---|
| Live model, same endpoint as planning | `OPENDIVE_LIVE_MODEL` |
| Live thinking | `OPENDIVE_LIVE_EFFORT` |
| Prices for the cost estimate, dollars per million tokens: input,output | `OPENDIVE_LIVE_PRICES` |
| Model calls per instruction (default 30) | `OPENDIVE_LIVE_CALL_LIMIT` |

## Known limits

- A press is reported as a press. What it led to is only called verified if the screen names it.
- Programs that run as administrator cannot be used. Live says so.
- Old Windows Forms programs give the entries of a tree no names, so those cannot be used.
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
