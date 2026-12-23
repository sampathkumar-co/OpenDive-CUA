"""The small bar that stays on top while Live is on: what it is doing, Stop, Talk and one question at a time.

It decides nothing. Every button calls the Workbench, which owns the session and the answers.
"""
import ctypes
from ctypes import wintypes as W
import hmac
import json
import queue
import re
import secrets
import threading
import tkinter as tk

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
    also by Live itself, allows nothing.
    """

    def __init__(self, folder, vault):
        self.file, self.vault = folder / "allowed-apps.json", vault
        self.slot = "OpenDive/allowed-apps/" + hmac.new(b"OpenDive", str(folder.resolve()).lower().encode(), "sha256").hexdigest()

    def sign(self, apps, secret):
        return hmac.new(secret.encode(), json.dumps(apps, sort_keys=True).encode(), "sha256").hexdigest()

    def read(self):
        try:
            stored = json.loads(self.file.read_bytes()[:262144])
            secret = self.vault.read(self.slot)
            apps = stored["apps"]
            if (not secret or not isinstance(apps, list) or len(apps) > 256 or not hmac.compare_digest(self.sign(apps, secret), stored["signature"])
                    or any(set(app) != {"id", "name"} or not all(isinstance(text, str) for text in app.values()) for app in apps)):
                return []
            return apps
        except (OSError, ValueError, KeyError, TypeError, AttributeError):
            return []

    def write(self, apps):
        secret = self.vault.read(self.slot)
        if not secret:
            secret = secrets.token_hex(32)
            self.vault.write(self.slot, secret)
        temporary = self.file.with_suffix(".tmp")
        temporary.write_text(json.dumps({"apps": apps, "signature": self.sign(apps, secret)}), encoding="utf-8")
        temporary.replace(self.file)

    def add(self, app):
        self.write([known for known in self.read() if known["id"] != app["id"]][-255:] + [{"id": app["id"], "name": app["name"]}])

    def remove(self, identity):
        self.write([known for known in self.read() if known["id"] != identity])


def plain_question(prompt):
    """The question in a few words, and why it is asked. The full text stays in the main window."""
    text, facts = prompt, {}
    # The details end the text. What the user typed may hold a brace too.
    for brace in re.finditer(r" \{", prompt):
        try:
            facts = json.loads(prompt[brace.start() + 1:])
            text = prompt[:brace.start()]
            break
        except ValueError:
            continue
    if prompt.startswith(START):
        scope = facts.get("scope", {})
        where = scope.get("application") or scope.get("page") or (scope.get("window") or {})
        target = facts.get("planning_destination") or {}
        goes = target.get("endpoint", "") if isinstance(target, dict) else str(target)
        host = re.sub(r"^https?://([^/]+).*$", r"\1", goes) or "your model"
        title = scope.get("window") if isinstance(scope.get("window"), str) else ""
        return f"Use {str(where)[:60]}?", (f"{title[:70]}\n" if title else "") + f"What this window shows and what you say go to {host}. Boxes for passwords, PINs, codes and keys are left out."
    question, _, reason = text.partition(" Reason for asking: ")
    question = re.sub(r"^Live wants to (.*)\. Allow (it|all of it)\?$", r"\1?", question)
    return question[:1].upper() + question[1:260], ("Asking because " + reason.rstrip(". ") + ".")[:200] if reason else ""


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
        self.state, self.detail = "Off", ""
        self.window = window = tk.Toplevel(app.root, bg=BG, highlightthickness=1, highlightbackground="#3a4150")
        window.withdraw()
        window.overrideredirect(True)
        window.attributes("-topmost", True)
        top = tk.Frame(window, bg=BG, padx=12, pady=8)
        top.pack(fill="x")
        self.dot = tk.Label(top, text="●", bg=BG, fg=MUTED, font=("Segoe UI", 11))
        self.dot.pack(side="left")
        self.label = tk.Label(top, bg=BG, fg=FG, font=("Segoe UI Semibold", 10), anchor="w", width=46)
        self.label.pack(side="left", padx=(6, 10), fill="x", expand=True)
        self.talk = self.button(top, "Talk", app.toggle_talk, FIELD, FG)
        self.stop = self.button(top, "Stop", lambda: app.cancel(True), "#4c2b34", RED)
        self.open = self.button(top, "☰", app.show_window, FIELD, MUTED)
        line = tk.Frame(window, bg=BG, padx=12)
        line.pack(fill="x", pady=(0, 9))
        self.words = tk.Entry(line, bg=FIELD, fg=FG, insertbackground=FG, relief="flat", font=("Segoe UI", 10))
        self.words.pack(fill="x", ipady=5)
        self.words.bind("<Button-1>", lambda _: self.words.focus_force())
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
        self.window.withdraw()
        if self.keys:
            self.keys.close()
            self.keys = None

    def grab(self, event):
        self.start = (event.x_root - self.window.winfo_x(), event.y_root - self.window.winfo_y())

    def move(self, event):
        self.place = (event.x_root - self.start[0], event.y_root - self.start[1])
        self.window.geometry("+%d+%d" % self.place)

    def tell(self, state, detail=""):
        self.state, self.detail = state, detail
        text = state if not detail else f"{state} · {detail}" if state in STATES else detail
        self.dot.configure(fg=STATES.get(state, MUTED))
        self.label.configure(text=text[:64])

    def ask(self, request):
        """Show the one open question, or none."""
        self.own = None
        if request is None:
            if self.asked is not None:
                self.asked = None
                self.question.pack_forget()
                self.fit()
            return
        question, why = plain_question(request["prompt"])
        starting = request["prompt"].startswith(START)
        self.put(request["id"], question, why, "Allow this time" if starting else "Yes", starting and request.get("lasting"))

    def ask_own(self, question, why, then):
        """A question of OpenDive itself, about the microphone. It never replaces one from the engine."""
        if self.app.pending is None:
            self.put(-1, question, why, "Allow", False)
            self.own = then

    def put(self, number, question, why, yes, lasting):
        self.asked = number
        self.asks.configure(text=question)
        self.why.configure(text=why)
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
            for part in (self.yes, self.always, self.no):
                part.configure(state="normal")

    def fit(self):
        self.window.update_idletasks()
        self.window.geometry("")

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
        if self.asked is not None and self.app.pending and self.app.pending["id"] == self.asked:
            self.app.reply(allow, always)

    def type(self, _event):
        words = self.words.get().strip()
        if words:
            self.words.delete(0, "end")
            self.app.run_live(words)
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
