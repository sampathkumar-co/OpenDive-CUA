"""The small bar that stays on top while Live is on: what it is doing, Stop, Talk and one question at a time.

It decides nothing. Every button calls the Workbench, which owns the session and the answers.
"""
import ctypes
from ctypes import wintypes as W
from dataclasses import dataclass
import hmac
import json
import ntpath
import os
import queue
import re
import secrets
import threading
import time
import tkinter as tk
from tkinter import font as tkfont
import unicodedata

BG, FIELD, FG, MUTED, BLUE, RED, AMBER, GREEN = "#15181f", "#262b35", "#f1f3f7", "#a9b2c1", "#91a9ff", "#ff9aa2", "#ffd08a", "#8fe3b0"
START = "Start Live here?"
STATES = {"Ready": GREEN, "Listening": BLUE, "Thinking": AMBER, "Working": BLUE, "Your answer": AMBER, "Stopped": MUTED, "Off": MUTED}
# The first shortcut that no other program uses is taken.
SHORTCUTS = {"talk": (("Ctrl+Alt+V", 0x56), ("Ctrl+Alt+T", 0x54), ("Ctrl+Alt+F9", 0x78)), "stop": (("Ctrl+Alt+S", 0x53), ("Ctrl+Alt+X", 0x58), ("Ctrl+Alt+F10", 0x79))}
# A question must be on screen for a moment before a click counts as its answer.
SETTLE_MS = 450


class AllowedApps:
    """Programs that need no starting question. Only a click of the user adds one.

    The list is signed with a secret from Credential Manager, so that text typed into the file,
    also by Live itself, allows nothing. Every change takes a new secret, so that an older copy of
    the file does not bring back a program that was removed.
    """

    # Why the last look at the file gave no list although there is one.
    problem = ""

    def __init__(self, folder, vault):
        self.file, self.vault = folder / "allowed-apps.json", vault
        self.slot = "OpenDive/allowed-apps/" + hmac.new(b"OpenDive", str(folder.resolve()).lower().encode(), "sha256").hexdigest()

    def sign(self, apps, secret):
        return hmac.new(secret.encode(), json.dumps(apps, sort_keys=True).encode(), "sha256").hexdigest()

    def read(self):
        self.problem = ""
        apps = self.stored()
        if apps is None:
            self.problem = "The list of apps that Live may always use could not be read, so Live asks for each app again."
        return apps or []

    def stored(self):
        """The list, or None if there is a file that does not count."""
        try:
            raw = self.file.read_bytes()
        except FileNotFoundError:
            return []
        except OSError:
            return None
        try:
            stored = json.loads(raw[:262144])
            secret = self.vault.read(self.slot)
            apps = stored["apps"]
            if (not secret or not isinstance(apps, list) or len(apps) > 256 or not hmac.compare_digest(self.sign(apps, secret), stored["signature"])
                    or any(set(app) != {"id", "name"} or not all(isinstance(text, str) for text in app.values()) for app in apps)):
                return None
            return apps
        except (OSError, ValueError, KeyError, TypeError, AttributeError, RecursionError):
            return None

    def write(self, apps):
        # The secret goes first. If the file cannot be written after it, the old list counts no more.
        secret = secrets.token_hex(32)
        self.vault.write(self.slot, secret)
        temporary = self.file.with_suffix(".tmp")
        temporary.write_text(json.dumps({"apps": apps, "signature": self.sign(apps, secret)}), encoding="utf-8")
        temporary.replace(self.file)

    def add(self, app):
        self.write([known for known in self.read() if known["id"] != app["id"]][-255:] + [{"id": app["id"], "name": app["name"]}])

    def remove(self, identity):
        self.write([known for known in self.read() if known["id"] != identity])


# Letters that are drawn as nothing.
BLANK = frozenset("\u034f\u115f\u1160\u17b4\u17b5\u2800\u3164\uffa0") | {chr(code) for code in range(0xFE00, 0xFE10)}
QUOTED = r'"(?:[^"\\]|\\.)*"'
# A question that is longer than this is read in the main window.
WHOLE = 900
FREE_PLAN = "generativelanguage.googleapis.com"


def plain_name(text, most=70):
    """A title or name as one line: nothing invisible, no line breaks, no change of direction, limited length."""
    shown = []
    for letter in str(text):
        kind = unicodedata.category(letter)
        if kind in {"Zl", "Zp", "Zs", "Cc"}:
            shown.append(" ")
        elif kind[0] != "C" and letter not in BLANK:
            shown.append(letter)
    line = " ".join("".join(shown).split())
    return line if len(line) <= most else line[:most - 1].rstrip() + "…"


def folder_of(identity):
    """The folder of a program that is neither packaged nor installed where only an administrator can write."""
    if not isinstance(identity, str) or not identity.startswith("file:"):
        return ""
    path = ntpath.normpath(identity[5:])
    usual = [os.environ.get(name) for name in ("SystemRoot", "ProgramFiles", "ProgramFiles(x86)", "ProgramW6432")]
    if any(place and path.lower().startswith(place.lower().rstrip("\\") + "\\") for place in usual):
        return ""
    folder = plain_name(ntpath.dirname(path), 400)
    return folder if len(folder) <= 110 else folder[:50] + " … " + folder[-55:]


def short_step(step):
    """One step on one line. Each quoted text is shortened by itself, so what is done and where stays visible."""
    def short(found):
        held = found.group()[1:-1]
        return found.group() if len(held) <= 60 else f'"{held[:45].rstrip()}… ({len(held) - 45} more)"'
    line = re.sub(QUOTED, short, plain_name(step, 20000))
    return line if len(line) <= 400 else line[:250] + " … " + line[-140:]


@dataclass
class Question:
    text: str
    why: str
    # False if something that a yes covers is not in the text. It is then answered in the main window.
    whole: bool = True


def on_the_way(step, route):
    """The step under way, and the route with the place it is at in brackets. Only shown, never obeyed."""
    route = [plain_name(part, 40) for part in route if isinstance(part, str) and part.strip()][:8] if isinstance(route, list) else []
    if len(route) < 2:
        return step
    low = step.lower()
    here = next((at for at in range(len(route) - 1, -1, -1) if route[at].lower() in low), None)
    return step + "\n" + " › ".join(f"[{part}]" if at == here else part for at, part in enumerate(route))


def read_question(prompt, lasting=None):
    """The question in a few words, and why it is asked. The full text stays in the main window."""
    text, facts = prompt, {}
    # The details end the text. What the user typed may hold a brace too.
    for brace in re.finditer(r" \{", prompt):
        try:
            found = json.loads(prompt[brace.start() + 1:])
        except (ValueError, RecursionError):
            continue
        if isinstance(found, dict):
            text, facts = prompt[:brace.start()], found
            break
    if prompt.startswith(START):
        scope = facts.get("scope") if isinstance(facts.get("scope"), dict) else {}
        window = scope.get("window")
        where = scope.get("application") or scope.get("page") or (window.get("name") if isinstance(window, dict) else window) or "this window"
        target = facts.get("planning_destination") or ""
        goes = str(target.get("endpoint", "")) if isinstance(target, dict) else str(target)
        host = re.search(r"https?://([^/\s\"]+)", goes)
        host = plain_name(host[1] if host else goes, 60) or "your model"
        title = plain_name(window) if isinstance(window, str) else ""
        folder = folder_of(lasting.get("id") if isinstance(lasting, dict) else scope.get("id"))
        why = [f"The program is in {folder}"] if folder else []
        why.append(f"What you say and what this window shows go to {host}. Other text shown there may be sent, also if it is private. "
                   "Password boxes and boxes whose name or caption says password, PIN, code or key are left out.")
        if host == FREE_PLAN:
            why.append("On Google's free plan, Google may use what is sent to improve its products.")
        return Question(f"Use {plain_name(where, 60)}?", "\n".join([title] * bool(title) + why))
    # What stands in quotes cannot end the question, whatever is written there.
    shape = re.fullmatch(rf'Live wants to ((?:[^"]|{QUOTED})*?)\. Allow (?:it|all of it)\?(?: Reason for asking: (.*))?', text, re.DOTALL)
    steps = facts.get("steps")
    if not (isinstance(steps, list) and steps and all(isinstance(step, str) and step.strip() for step in steps)):
        # An older engine puts the steps in the sentence only.
        steps = re.split(rf', and then (?=(?:[^"]|{QUOTED})*$)', shape[1]) if shape else []
    reason = plain_name(shape[2] or "", 2000).rstrip(". ") if shape else ""
    why = f"Asking because {reason[:1].lower() + reason[1:]}." if reason else ""
    # Which one it is, and what it takes the place of. A name alone does not tell two windows apart.
    section, where, now = (plain_name(facts.get(name) or "", most) for name, most in (("section", 80), ("where", 80), ("now", 60)))
    if steps and (section or where):
        why = f"In {section + ', ' if section else ''}{where or 'this window'}. {why}".strip()
    if now and steps and re.match(r"(?:put|replace|add|choose) ", str(steps[0])):
        why += f" It holds “{now}” now."
    if not steps:
        line = plain_name(text, WHOLE)
        return Question(line, "", not line.endswith("…"))
    lines = [short_step(step) for step in steps]
    lines = [line[:1].upper() + line[1:] for line in lines]
    asked = lines[0] + "?" if len(lines) == 1 else f"Do all {len(lines)} steps?\n" + "\n".join("• " + line for line in lines)
    whole = len(why) <= WHOLE
    if asks := plain_name(facts.get("asks") or "", 2000):
        asked += f"\nThis answers: {asks[:500]}" + ("…" if len(asks) > 500 else "")
        whole = whole and len(asks) <= 500
    return Question(asked, why[:WHOLE], whole)


def plain_question(prompt, lasting=None):
    question = read_question(prompt, lasting)
    return question.text, question.why


def several(data, name):
    """The entries of a list in an event, or none if it is missing or something else."""
    found = data.get(name)
    return [plain_name(entry, 200) for entry in found if str(entry).strip()] if isinstance(found, (list, tuple)) else [plain_name(found, 200)] if found else []


def count(data, name):
    found = data.get(name)
    return found if type(found) in (int, float) and found >= 0 else 0


def read_result(data, halted=False):
    """The result of one instruction as a word, what needs attention, and the rest of the sentence."""
    doubts, open_words = several(data, "not_kept") + several(data, "unclear"), several(data, "unexplained")
    say = plain_name(data.get("say") or "", 4000)
    steps = count(data, "steps")
    if halted:
        word = "Stopped."
    elif doubts or open_words or data.get("changes_checked") is False:
        word = "Please check."
    elif data.get("answered") is True:
        word = ""
    elif data.get("matched_request") is True:
        word = "Undone." if "undone" in data else "Done."
    else:
        word = "Not verified." if steps and not say.startswith("Nothing was changed.") else "Nothing was changed."
    if "undone" in data and doubts:
        say = say.partition(" Not undone:")[0]
    # What Live itself has to add, such as a step that was declined.
    say = f'{plain_name(data.get("note") or "", 400)} {say}'.strip()
    notes = [("Not undone: " if "undone" in data else "Not certain: ") + "; ".join(doubts) + "."] * bool(doubts) + ["Not covered: " + "; ".join(open_words) + "."] * bool(open_words)
    if say.startswith(word):
        say = say[len(word):].strip()
    return word, " ".join(notes), say


class HotKeys:
    """Two shortcuts that work in every program, on their own thread."""

    def __init__(self, notify):
        self.notify, self.thread_id, self.taken = notify, None, {}
        ready = threading.Event()
        self.thread = threading.Thread(target=self.run, args=(ready,), daemon=True)
        self.thread.start()
        ready.wait(2)

    def run(self, ready):
        user, kernel = ctypes.WinDLL("user32", use_last_error=True), ctypes.WinDLL("kernel32")
        self.thread_id = kernel.GetCurrentThreadId()
        # Control, Alt, and no repeat while held.
        for number, (does, choices) in enumerate(SHORTCUTS.items(), 1):
            for name, key in choices:
                if user.RegisterHotKey(None, number, 0x4003, key):
                    self.taken[does] = name
                    break
        ready.set()
        message = W.MSG()
        while user.GetMessageW(ctypes.byref(message), None, 0, 0) > 0:
            if message.message == 0x0312:
                self.notify(list(SHORTCUTS)[message.wParam - 1])
        for number in (1, 2):
            user.UnregisterHotKey(None, number)

    def close(self):
        if self.thread_id:
            ctypes.WinDLL("user32").PostThreadMessageW(self.thread_id, 0x0012, 0, 0)
            self.thread.join(1)


class LiveBar:
    def __init__(self, app):
        self.app, self.pressed = app, queue.Queue()
        self.keys = None
        self.talk_text = "Talk"
        self.asked = self.own = None
        # When the open question appeared, and whether all of it is shown.
        self.shown_at, self.whole = 0, True
        # When the person began to type what stands in the field.
        self.began = None
        self.state, self.detail = "Off", ""
        self.window = window = tk.Toplevel(app.root, bg=BG, highlightthickness=1, highlightbackground="#3a4150")
        window.withdraw()
        window.overrideredirect(True)
        window.attributes("-topmost", True)
        top = tk.Frame(window, bg=BG, padx=12, pady=8)
        top.pack(fill="x")
        self.dot = tk.Label(top, text="●", bg=BG, fg=MUTED, font=("Segoe UI", 11))
        self.dot.pack(side="left")
        self.font = tkfont.Font(root=app.root, font=("Segoe UI Semibold", 10))
        self.wide = self.font.measure("0") * 46
        self.label = tk.Label(top, bg=BG, fg=FG, font=self.font, anchor="w", justify="left", width=46, wraplength=self.wide)
        self.label.pack(side="left", padx=(6, 10), fill="x", expand=True)
        self.talk = self.button(top, "Talk", app.toggle_talk, FIELD, FG)
        self.stop = self.button(top, "Stop", lambda: app.cancel(True), "#4c2b34", RED)
        self.open = self.button(top, "☰", app.show_window, FIELD, MUTED)
        line = tk.Frame(window, bg=BG, padx=12)
        line.pack(fill="x", pady=(0, 9))
        self.words = tk.Entry(line, bg=FIELD, fg=FG, insertbackground=FG, relief="flat", font=("Segoe UI", 10))
        self.words.pack(fill="x", ipady=5)
        self.words.bind("<Button-1>", lambda _: self.words.focus_force())
        self.words.bind("<Key>", self.begin)
        self.words.bind("<Return>", self.type)
        self.words.bind("<Escape>", lambda _: app.cancel(True))
        self.question = tk.Frame(window, bg=BG, padx=12)
        self.asks = tk.Label(self.question, bg=BG, fg=FG, font=("Segoe UI Semibold", 11), justify="left", anchor="w", wraplength=560)
        self.asks.pack(fill="x")
        self.why = tk.Label(self.question, bg=BG, fg=MUTED, font=("Segoe UI", 9), justify="left", anchor="w", wraplength=560)
        self.why.pack(fill="x", pady=(2, 8))
        row = tk.Frame(self.question, bg=BG)
        row.pack(fill="x", pady=(0, 10))
        self.yes = self.button(row, "Yes", lambda: self.answer(True), BLUE, BG, side="left")
        self.always = self.button(row, "Always allow this app", lambda: self.answer(True, True), FIELD, FG, side="left")
        self.no = self.button(row, "No", lambda: self.answer(False), FIELD, FG, side="left")
        for part in (top, self.label, self.dot):
            part.bind("<ButtonPress-1>", self.grab)
            part.bind("<B1-Motion>", self.move)
        self.place = None

    @staticmethod
    def button(parent, text, command, back, front, side="right"):
        made = tk.Button(parent, text=text, command=command, bg=back, fg=front, activebackground=back, activeforeground=front, relief="flat", borderwidth=0,
                         padx=12, pady=4, font=("Segoe UI Semibold", 9), takefocus=False, cursor="hand2", disabledforeground="#6d7686")
        made.pack(side=side, padx=(6, 0) if side == "right" else (0, 6))
        return made

    def visible(self):
        return bool(self.window.winfo_viewable())

    def show(self):
        if self.window.state() == "normal":
            return
        self.window.update_idletasks()
        if self.place is None:
            self.place = ((self.window.winfo_screenwidth() - self.window.winfo_reqwidth()) // 2, 14)
        self.window.geometry("+%d+%d" % self.place)
        self.window.deiconify()
        self.window.update_idletasks()
        self.fit()
        # A click here must not take the keyboard from the program that is being used. That would close its menus.
        user = ctypes.WinDLL("user32")
        user.GetWindowLongPtrW.restype = user.SetWindowLongPtrW.restype = ctypes.c_ssize_t
        user.GetWindowLongPtrW.argtypes = [W.HWND, ctypes.c_int]
        user.SetWindowLongPtrW.argtypes = [W.HWND, ctypes.c_int, ctypes.c_ssize_t]
        handle = int(self.window.wm_frame(), 16)
        user.SetWindowLongPtrW(handle, -20, user.GetWindowLongPtrW(handle, -20) | 0x08000000 | 0x80)
        self.window.attributes("-topmost", True)
        if not self.keys:
            self.keys = HotKeys(self.pressed.put)
            for does, button, text in (("talk", self.talk, "Talk"), ("stop", self.stop, "Stop")):
                button.configure(text=f"{text}  {self.keys.taken[does]}" if does in self.keys.taken else text)
            self.talk_text = self.talk["text"]

    def hide(self):
        """Out of sight, with its shortcuts free for other programs."""
        self.asked = self.own = None
        self.question.pack_forget()
        self.window.withdraw()
        self.close()

    def grab(self, event):
        self.start = (event.x_root - self.window.winfo_x(), event.y_root - self.window.winfo_y())

    def move(self, event):
        self.place = (event.x_root - self.start[0], event.y_root - self.start[1])
        self.window.geometry("+%d+%d" % self.place)

    def tell(self, state, detail="", result=False, attention=False):
        """What goes on. A result stands alone, as its first word says how it went."""
        detail, _, way = detail.partition("\n") if state == "Working" and not result else (detail, "", "")
        detail = plain_name(detail, 1000)
        self.state, self.detail = state, detail
        text = state if not detail else f"{state} · {detail}" if state in STATES and not result else detail
        self.dot.configure(fg=AMBER if attention else STATES.get(state, MUTED))
        shown = self.clip(text, 1 if state in ("Thinking", "Working") else 3)
        # The route stands on a line of its own.
        self.label.configure(text=f"{shown}\n{self.clip(plain_name(way, 1000), 1)}" if way else shown)
        if self.window.state() == "normal":
            self.fit()

    def clip(self, text, most):
        """As much of the text as fits into so many lines. The label itself does the wrapping."""
        # A little less than the label has, as Tk counts the space at the end of a line too.
        wide = self.wide - self.font.measure("  ")

        def lines(words):
            used, line = 1, ""
            for word in words:
                longer = f"{line} {word}" if line else word
                if self.font.measure(longer) <= wide:
                    line = longer
                    continue
                used += bool(line)
                line = word
                while self.font.measure(line) > wide:
                    size = next(size for size in range(1, len(line) + 1) if self.font.measure(line[:size + 1]) > wide)
                    used, line = used + 1, line[size:]
            return used
        words = text.split(" ")
        if lines(words) <= most:
            return text
        while len(words) > 1 and lines(words[:-1] + [words[-1] + "…"]) > most:
            words.pop()
        last = words[-1]
        while len(last) > 1 and lines(words[:-1] + [last + "…"]) > most:
            last = last[:-1]
        return " ".join(words[:-1] + [last]) + "…"

    def ask(self, request):
        """Show the one open question, or none."""
        self.own = None
        if request is None:
            if self.asked is not None:
                self.asked = None
                self.question.pack_forget()
                self.fit()
            return
        question = read_question(request["prompt"], request.get("lasting"))
        starting = request["prompt"].startswith(START)
        self.put(request["id"], question.text, question.why, "Allow this time" if starting else "Yes", starting and request.get("lasting"), question.whole)

    def ask_own(self, question, why, then):
        """A question of OpenDive itself, about the microphone. It never replaces one from the engine."""
        if self.app.pending is None:
            self.put(-1, question, why, "Allow", False)
            self.own = then

    def put(self, number, question, why, yes, lasting, whole=True):
        # The same question may be put again, with buttons that already work.
        if self.asked != number or number == -1:
            self.shown_at = time.monotonic()
        self.asked = number
        self.whole = whole
        self.asks.configure(text=question)
        self.why.configure(text=why)
        if whole and self.needed() > self.room():
            self.whole = whole = False
            self.asks.configure(text=question.split("\n")[0] if "\n" in question else question[:120] + "…")
        if not whole:
            # A yes covers all of it, so it is given where all of it can be read.
            self.why.configure(text="This question is too long for this bar. Press ☰ to read all of it and to answer in the main window. No also works here.")
        self.yes.configure(text=yes)
        self.always.pack_forget()
        if lasting:
            self.always.pack(side="left", padx=(0, 6), after=self.yes)
        for part in (self.yes, self.always, self.no):
            part.configure(state="disabled")
        self.window.after(SETTLE_MS, lambda: self.settle(number))
        self.question.pack(fill="x")
        self.fit()
        self.show()
        self.window.lift()

    def settle(self, number):
        if self.asked == number:
            for part in (self.yes, self.always, self.no) if self.whole else (self.no,):
                part.configure(state="normal")

    def screen(self):
        """The usable part of the screen that the bar is on: left, top, right, bottom."""
        class Monitor(ctypes.Structure):
            _fields_ = [("size", W.DWORD), ("whole", W.RECT), ("work", W.RECT), ("flags", W.DWORD)]
        user = ctypes.WinDLL("user32")
        user.MonitorFromPoint.argtypes, user.MonitorFromPoint.restype = [W.POINT, W.DWORD], W.HANDLE
        user.GetMonitorInfoW.argtypes = [W.HANDLE, ctypes.POINTER(Monitor)]
        found = Monitor(size=ctypes.sizeof(Monitor))
        at = self.place or (self.window.winfo_screenwidth() // 2, 14)
        if user.GetMonitorInfoW(user.MonitorFromPoint(W.POINT(at[0] + 40, at[1] + 20), 2), ctypes.byref(found)):
            return found.work.left, found.work.top, found.work.right, found.work.bottom
        return 0, 0, self.window.winfo_screenwidth(), self.window.winfo_screenheight()

    def room(self):
        _, top, _, bottom = self.screen()
        return bottom - top - 20

    def needed(self):
        """The height with the question that is being put."""
        self.question.pack(fill="x")
        self.window.update_idletasks()
        return self.window.winfo_reqheight()

    def fit(self):
        """Grow or shrink with the text. The buttons under it stay on the screen."""
        self.window.update_idletasks()
        self.window.geometry("")
        if self.place is None:
            return
        left, top, right, bottom = self.screen()
        x = max(left, min(self.place[0], right - self.window.winfo_reqwidth()))
        y = max(top, min(self.place[1], bottom - self.window.winfo_reqheight()))
        # The place the user chose is kept for when the text is short again.
        self.window.geometry("+%d+%d" % (x, y))

    def voice(self, state):
        """What the microphone is doing, on the Talk button."""
        text = {"Listening": "● Listening", "Hearing": "● Hearing you", "Processing": "● One moment", "Speaking": "● Speaking", "Connecting": "Connecting", "Ready": "● On"}.get(state)
        self.talk.configure(text=text or self.talk_text, fg=BLUE if text else FG)

    def answer(self, allow, always=False):
        if self.own and self.asked == -1:
            then, self.own, self.asked = self.own, None, None
            self.question.pack_forget()
            self.fit()
            if allow:
                then()
            return
        if self.asked is not None and self.app.pending and self.app.pending["id"] == self.asked and (self.whole or not allow):
            self.app.reply(allow, always)

    def begin(self, _event):
        if not self.words.get():
            self.began = time.monotonic()

    def type(self, _event):
        words = self.words.get().strip()
        if words:
            self.words.delete(0, "end")
            began, self.began = self.began, None
            self.app.run_live(words, began=began)
        return "break"

    def poll(self):
        while True:
            try:
                key = self.pressed.get_nowait()
            except queue.Empty:
                return
            if key == "talk":
                self.app.toggle_talk()
            elif key == "stop":
                self.app.cancel(True)

    def close(self):
        if self.keys:
            self.keys.close()
            self.keys = None
