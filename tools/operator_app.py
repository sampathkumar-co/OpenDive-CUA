"""OpenDive's Windows workbench. All task effects run in the Rust broker."""
import argparse
import ctypes
from ctypes import wintypes as W
from datetime import datetime, timezone
import hashlib
from hmac import compare_digest
import json
import os
from pathlib import Path
import queue
import re
import subprocess
import sys
import tempfile
import threading
import time
import tkinter as tk
from tkinter import filedialog, messagebox, simpledialog, ttk
import uuid
from urllib.parse import urlsplit

from live_bar import START, AllowedApps, LiveBar, count, on_the_way, plain_name, read_question, read_result, several, short_step
from operator_console import Console
from operator_voice import VOICE_KEY, VoicePanel
from voice_live import plain_words, read_words

BG, PANEL, FIELD = "#111318", "#1a1d24", "#22262f"
FG, MUTED, BLUE = "#f1f3f7", "#a9b2c1", "#91a9ff"
BORDER, HOVER, PRESSED = "#363d49", "#2d3440", "#343e51"
APPROVAL = b"OPENDIVE_APPROVAL "
# The engine closes menus that it opened before it ends. After this it is ended.
STOP_MS = 400
# How long an instruction may take to end after a No, before the whole session is stopped.
HALT_MS = 3000

def validate_approval_event(event,session,last_id):
    review_id=event.get("id")
    prompt=event.get("prompt")
    if type(review_id) is not int or not last_id<review_id<2**64 or not isinstance(prompt,str):
        raise ValueError("Invalid runtime approval")
    digest=hashlib.sha256(session.encode("ascii")+review_id.to_bytes(8,"big")+prompt.encode("utf-8"))
    if "image_review" in event:
        image_review=event["image_review"]
        if not isinstance(image_review,dict) or not re.fullmatch(r"[0-9a-f]{64}",str(image_review.get("sha256_base64",""))):
            raise ValueError("Invalid runtime image review")
        digest.update(image_review["sha256_base64"].encode("ascii"))
    if "lasting" in event:
        app=event["lasting"]
        if not prompt.startswith(START) or not isinstance(app,dict) or set(app)!={"id","name"} or not all(isinstance(text,str) and text for text in app.values()):
            raise ValueError("Invalid runtime application")
        for part in ("id","name"):
            digest.update(app[part].encode("utf-8")+b"\0")
    review=event.get("review")
    if not isinstance(review,str) or not compare_digest(digest.hexdigest(),review):
        raise ValueError("Runtime approval belongs to another session or prompt")
    return review_id

# How often to ask. Every choice keeps the silent per-action checks.
APPROVALS={"Only when it matters":"objective","Once for each plan":"objective_plan","For every step":"strict"}
OBJECTIVE_STATUS = {
    "fully_verified": "Verification recorded",
    "partially_satisfied": "Objective partially verified",
    "unsupported": "Objective unsupported",
    "blocked": "Objective blocked",
    "effect_uncertain": "Effect uncertain. Review the application state.",
    "cancelled": "Stopped",
}
LEGACY_TERMINAL_EVENTS = {
    "completed", "adaptive_browser_completed", "browser_objective_verified",
    "native_objective_verified", "public_research_verified", "adaptive_desktop_completed",
    "workflow_graph_finished", "workflow_stages_finished",
}
PROFILES = {
    "Planning endpoint": "OPENDIVE_PLANNING_ENDPOINT", "Planning model": "OPENDIVE_MODEL",
    "Live model (optional, same endpoint)": "OPENDIVE_LIVE_MODEL",
    "Live thinking (none, minimal, low, medium, high)": "OPENDIVE_LIVE_EFFORT",
    "Live prices ($ per million tokens: input,output)": "OPENDIVE_LIVE_PRICES",
    "Acceptance output (auto, json_object, json_schema)": "OPENDIVE_ACCEPTANCE_OUTPUT",
    "Workflow output (auto, json_object, json_schema)": "OPENDIVE_WORKFLOW_OUTPUT",
    "Public search JSON endpoint": "OPENDIVE_PUBLIC_SEARCH_ENDPOINT",
    "Objective planning calls (0–3)": "OPENDIVE_OBJECTIVE_CALL_LIMIT",
    "Extra research recovery calls (0–2)": "OPENDIVE_RESEARCH_RECOVERY_CALLS",
    "Reasoning escalation profile (JSON)": "OPENDIVE_ESCALATION_CONFIG",
    "Objective inference budget (JSON)": "OPENDIVE_OBJECTIVE_INFERENCE_BUDGET",
    "Remote vision profile (JSON)": "OPENDIVE_VISION_CONFIG", "Local vision Python": "OPENDIVE_LOCAL_PYTHON",
    "Local vision model": "OPENDIVE_LOCAL_MODEL",
    "Remote vision calls per task (0–100)": "OPENDIVE_VISION_CALL_LIMIT",
}
KEYS = {
    "Planning gateway": "OPENDIVE_PLANNING_API_KEY", "OpenAI": "OPENDIVE_API_KEY",
    "Reasoning escalation": "OPENDIVE_ESCALATION_API_KEY",
    "Anthropic vision": "OPENDIVE_ANTHROPIC_API_KEY", "Gemini vision": "OPENDIVE_GEMINI_API_KEY",
    "Compatible vision": "OPENDIVE_VISION_COMPATIBLE_API_KEY", "Gemini voice": VOICE_KEY,
    "Compatible vision fallback": "OPENDIVE_VISION_FALLBACK_COMPATIBLE_API_KEY",
}

VISION_KEYS = {key for name, key in KEYS.items() if "vision" in name}


def function(dll, name, args, result):
    call = getattr(dll, name)
    call.argtypes = args
    call.restype = result
    return call


def pass_foreground():
    """The program the user is typing in may pass on its right to come to the front. Windows
    ignores this from any other program, and takes the right back with the next key or click."""
    function(ctypes.WinDLL("user32"), "AllowSetForegroundWindow", [W.DWORD], W.BOOL)(0xFFFFFFFF)


class Credential(ctypes.Structure):
    _fields_ = [
        ("flags", W.DWORD), ("kind", W.DWORD), ("target", W.LPWSTR), ("comment", W.LPWSTR),
        ("written", W.FILETIME), ("size", W.DWORD), ("blob", ctypes.c_void_p), ("persist", W.DWORD),
        ("attributes_count", W.DWORD), ("attributes", ctypes.c_void_p), ("alias", W.LPWSTR), ("user", W.LPWSTR),
    ]


def settings_text(profile,key,title):
    try:
        return json.loads(profile[key])
    except ValueError:
        raise ValueError(f"{title} is not valid JSON. Correct it or leave it empty.") from None


def older_target(key,profile):
    """Where a vision key was kept when even a space in its settings counted."""
    return f'OpenDive/{key}/{hashlib.sha256(profile.get("OPENDIVE_VISION_CONFIG","").encode("utf-8")).hexdigest()}'


class Vault:
    def __init__(self):
        dll = ctypes.WinDLL("advapi32", use_last_error=True)
        ptr = ctypes.POINTER(Credential)
        self.read_entry = function(dll, "CredReadW", [W.LPCWSTR, W.DWORD, W.DWORD, ctypes.POINTER(ptr)], W.BOOL)
        self.write_entry = function(dll, "CredWriteW", [ptr, W.DWORD], W.BOOL)
        self.delete_entry = function(dll, "CredDeleteW", [W.LPCWSTR, W.DWORD, W.DWORD], W.BOOL)
        self.free = function(dll, "CredFree", [ctypes.c_void_p], None)

    @staticmethod
    def target(key, profile):
        if key=="OPENDIVE_ESCALATION_API_KEY":
            binding=json.loads(profile.get("OPENDIVE_ESCALATION_CONFIG","{}")).get("endpoint","")
        else:
            binding = (profile.get("OPENDIVE_PLANNING_ENDPOINT", "") if key == "OPENDIVE_PLANNING_API_KEY"
                   else "" if key in {"OPENDIVE_API_KEY", VOICE_KEY} else profile.get("OPENDIVE_VISION_CONFIG", ""))
            if binding and key not in {"OPENDIVE_PLANNING_API_KEY","OPENDIVE_API_KEY",VOICE_KEY}:
                # The same settings, however they are written.
                try:
                    binding=json.dumps(json.loads(binding),sort_keys=True,separators=(",",":"))
                except ValueError:
                    pass
        return f'OpenDive/{key}/{hashlib.sha256(binding.encode("utf-8")).hexdigest()}'

    def read(self, target):
        entry = ctypes.POINTER(Credential)()
        if not self.read_entry(target, 1, 0, ctypes.byref(entry)):
            if ctypes.get_last_error() == 1168:
                return None
            raise ctypes.WinError(ctypes.get_last_error())
        try:
            return ctypes.string_at(entry.contents.blob, entry.contents.size).decode("utf-8")
        finally:
            self.free(entry)

    def write(self, target, key):
        raw = key.encode("utf-8")
        if not 1 <= len(raw) <= 1024 or any(ord(char) < 33 or ord(char) == 127 for char in key):
            raise ValueError("Use a key of up to 1024 bytes without spaces or control characters")
        buffer = ctypes.create_string_buffer(raw)
        entry = Credential(kind=1, target=target, size=len(raw), blob=ctypes.addressof(buffer),
                           persist=2, user="OpenDive")
        try:
            if not self.write_entry(ctypes.byref(entry), 0):
                raise ctypes.WinError(ctypes.get_last_error())
        finally:
            ctypes.memset(buffer, 0, ctypes.sizeof(buffer))

    def delete(self, target):
        if not self.delete_entry(target, 1, 0) and ctypes.get_last_error() != 1168:
            raise ctypes.WinError(ctypes.get_last_error())


class StopEvent:
    def __init__(self):
        dll = ctypes.WinDLL("kernel32", use_last_error=True)
        create = function(dll, "CreateEventW", [ctypes.c_void_p, W.BOOL, W.BOOL, W.LPCWSTR], W.HANDLE)
        self.signal = function(dll, "SetEvent", [W.HANDLE], W.BOOL)
        self.close_handle = function(dll, "CloseHandle", [W.HANDLE], W.BOOL)
        self.name = "Local\\OpenDiveOperator-" + uuid.uuid4().hex
        self.handle = create(None, True, False, self.name)
        if not self.handle:
            raise ctypes.WinError(ctypes.get_last_error())

    def close(self):
        self.close_handle(self.handle)


class OpenOnce:
    """One Live start per data folder. A later one asks the first to show itself."""
    def __init__(self, data):
        dll = ctypes.WinDLL("kernel32", use_last_error=True)
        create = function(dll, "CreateEventW", [ctypes.c_void_p, W.BOOL, W.BOOL, W.LPCWSTR], W.HANDLE)
        self.signal = function(dll, "SetEvent", [W.HANDLE], W.BOOL)
        self.wait = function(dll, "WaitForSingleObject", [W.HANDLE, W.DWORD], W.DWORD)
        self.close_handle = function(dll, "CloseHandle", [W.HANDLE], W.BOOL)
        name = "Local\\OpenDiveLive-" + hashlib.sha256(os.path.normcase(str(data)).encode()).hexdigest()
        self.handle = create(None, False, False, name)
        if not self.handle:
            raise ctypes.WinError(ctypes.get_last_error())
        self.first = ctypes.get_last_error() != 183

    def ask_first(self):
        pass_foreground()
        self.signal(self.handle)

    def asked(self):
        return self.wait(self.handle, 0) == 0

    def close(self):
        self.close_handle(self.handle)


def live_missing(profile, has_key):
    """What a Live start still needs, in words, and the credential it belongs to."""
    endpoint = profile.get("OPENDIVE_PLANNING_ENDPOINT", "")
    missing = [] if profile.get("OPENDIVE_MODEL") else ["Planning model"]
    if not endpoint:
        # Without an endpoint the engine uses OpenAI and its key.
        if has_key("OpenAI"):
            return missing, "OpenAI"
        return ["Planning endpoint", *missing, "Planning gateway key"], "Planning gateway"
    if urlsplit(endpoint).hostname not in {"127.0.0.1", "::1", "localhost"} and not has_key("Planning gateway"):
        missing.append("Planning gateway key")
    return missing, "Planning gateway"


def load(path, default, broken=None):
    """What is saved, or the default. A file that is there and cannot be used is named in broken."""
    try:
        with path.open("rb") as source:
            raw = source.read(262145)
        if len(raw) <= 262144 and isinstance(obj := json.loads(raw), type(default)):
            return obj
    except FileNotFoundError:
        return default
    except (OSError, ValueError, RecursionError):
        pass
    if broken is not None:
        broken.append(path.name)
    return default


def save(path, value):
    with tempfile.NamedTemporaryFile(mode="w", encoding="utf-8", dir=path.parent, delete=False) as stream:
        temp = Path(stream.name)
        try:
            json.dump(value, stream, ensure_ascii=True)
        except BaseException:
            stream.close()
            temp.unlink(missing_ok=True)
            raise
    try:
        temp.replace(path)
    finally:
        temp.unlink(missing_ok=True)


class Workbench:
    live_session, live = False, None
    # Set only by a start with --live.
    once, bar_first, live_waiting = None, False, False
    # working: an instruction is under way. halting: it was told to end. halted: its result is still to come.
    working, halting, halted = False, None, False
    started = said_at = asked_at = 0
    began = None
    finished_text, attention, trouble = "", False, ""
    def __init__(self, root, binary, data=None):
        self.root, self.binary = root, binary
        self.data = data or Path(os.environ["LOCALAPPDATA"]) / "OpenDive"
        self.data.mkdir(parents=True, exist_ok=True)
        self.vault = Vault()
        self.allowed = AllowedApps(self.data,self.vault)
        # The route of the instruction under way, as far as it is known.
        self.way = []
        self.closed_question = 0
        self.started = time.monotonic()
        broken = []
        self.preferences = load(self.data / "preferences.json", {}, broken)
        self.process = self.stop_event = self.pending = None
        self.waiting_for_focus = False
        self.events = queue.Queue(maxsize=1024)
        self.paused = self.stopping = self.closing = False
        self.recipes = {}
        self.history = load(self.data / "history.json", [], broken)
        self.workspace, self.task = tk.StringVar(), tk.StringVar()
        self.target = tk.StringVar(value="Workspace files")
        self.route_offer = None
        self.window_scope_role = "desktop"
        self.window_choices = None
        self.voice_draft_origin = None
        self.last_verified_timing = None
        self.cloud, self.learn = tk.BooleanVar(), tk.BooleanVar()
        self.upload = tk.BooleanVar(value=self.preferences.get("uploads") is True)
        self.upload.trace_add("write", lambda *_: self.remember("uploads", self.upload.get()))
        self.approvals=tk.StringVar(value=next(iter(APPROVALS)))
        self.objective_mode = tk.BooleanVar(value=True)
        self.live = tk.BooleanVar()
        self.live_session = False
        self.auto_discovery = tk.BooleanVar()
        self.retain, self.diagnostics = tk.BooleanVar(), tk.BooleanVar()
        self.status, self.meter = tk.StringVar(value="Ready"), tk.StringVar(value="No execution yet")
        previous = load(self.data / "providers.json", {}, broken)
        self.fields = {key: tk.StringVar(value=previous.get(key, "2" if key == "OPENDIVE_VISION_CALL_LIMIT" else ""))
                       for key in PROFILES.values()}
        root.title("OpenDive")
        root.geometry("1180x790")
        root.minsize(820, 660)
        root.configure(bg=BG)
        root.protocol("WM_DELETE_WINDOW", self.close)
        root.bind("<Escape>", lambda _:self.cancel(True))
        root.bind("<Control-Return>", lambda _:self.run_task())
        self.layout()
        self.render_history()
        self.bar = LiveBar(self)
        self.live.trace_add("write", self.live_switched)
        # The program starts without what cannot be read, and says so.
        self.trouble = " ".join([f"These saved settings could not be read and are not used: {', '.join(broken)}."] * bool(broken)
                                + [self.allowed.problem] * bool(self.allowed.problem))
        if self.trouble:
            self.status.set(self.trouble)
        self.watch_bar()

    def layout(self):
        style = ttk.Style(self.root)
        style.theme_use("clam")
        style.configure(".", font=("Segoe UI", 10), background=PANEL, foreground=FG,
                        fieldbackground=FIELD, bordercolor=BORDER, lightcolor=BORDER,
                        darkcolor=BORDER, focuscolor=BLUE, troughcolor=BG)
        style.configure("TFrame", background=PANEL)
        style.configure("TLabel", background=PANEL, foreground=FG)
        style.configure("Muted.TLabel", foreground=MUTED)
        style.configure("Heading.TLabel", font=("Segoe UI Semibold", 16), foreground=FG)
        style.configure("Section.TLabel", font=("Segoe UI Semibold", 11), foreground=FG)
        style.configure("TButton", padding=(13, 8), background=FIELD, borderwidth=1)
        style.map("TButton", background=[("disabled", PANEL), ("pressed", PRESSED), ("active", HOVER)],
                  foreground=[("disabled", "#788393")])
        style.configure("Primary.TButton", background=BLUE, foreground=BG, font=("Segoe UI Semibold", 10))
        style.map("Primary.TButton", background=[("disabled", FIELD), ("pressed", "#728ce7"), ("active", "#b0c1ff")],
                  foreground=[("disabled", "#788393"), ("!disabled", BG)])
        style.configure("Danger.TButton", background="#382329", foreground="#ffb9be", bordercolor="#70404a")
        style.map("Danger.TButton", background=[("pressed", "#62323c"), ("active", "#4c2b34")])
        style.configure("TCheckbutton", padding=(3, 4), background=PANEL)
        style.map("TCheckbutton", background=[("active", PANEL)], indicatorcolor=[("selected", BLUE)])
        style.configure("TEntry", padding=(9, 7), insertcolor=FG)
        style.configure("TCombobox", padding=(8, 6), arrowcolor=MUTED)
        style.map("TCombobox", fieldbackground=[("readonly", FIELD)], foreground=[("readonly", FG)])
        style.configure("TNotebook", background=BG, borderwidth=0, tabmargins=(0, 0, 0, 0))
        style.configure("TNotebook.Tab", padding=(17, 11), background=BG, foreground=MUTED,
                        borderwidth=0, lightcolor=BORDER, darkcolor=BORDER, bordercolor=BORDER,
                        font=("Segoe UI Semibold", 10))
        style.map("TNotebook.Tab", expand=[("selected", (0, 0, 0, 0))], background=[("selected", PANEL), ("active", FIELD)],
                  foreground=[("selected", FG), ("active", FG)])
        style.configure("Treeview", background=FIELD, fieldbackground=FIELD, foreground=FG,
                        rowheight=32, borderwidth=0)
        style.map("Treeview", background=[("selected", PRESSED)], foreground=[("selected", FG)])
        style.configure("Treeview.Heading", background=PANEL, foreground=MUTED,
                        font=("Segoe UI Semibold", 10), padding=(8, 8), borderwidth=0)
        style.configure("TPanedwindow", background=PANEL)
        style.configure("Sash", sashthickness=7)
        for orientation in ("Vertical", "Horizontal"):
            scrollbar = orientation + ".TScrollbar"
            style.configure(scrollbar, background=BORDER, troughcolor=PANEL, arrowcolor=MUTED,
                            bordercolor=PANEL, lightcolor=BORDER, darkcolor=BORDER)
            style.map(scrollbar, background=[("active", "#555f70"), ("pressed", MUTED)])
        # Keep the emergency stop in the application chrome, outside navigation.
        header = tk.Frame(self.root, bg=BG, padx=24, pady=15)
        header.pack(fill="x")
        tk.Label(header, text="OpenDive", font=("Segoe UI Semibold", 21), bg=BG, fg=FG).pack(side="left")
        tk.Label(header, text="Workbench", font=("Segoe UI", 10), bg=BG, fg=MUTED).pack(side="left", padx=(12, 0))
        ttk.Button(header, text="Emergency stop  ·  Esc", style="Danger.TButton",
                   command=lambda: self.cancel(True)).pack(side="right")
        self.tabs = ttk.Notebook(self.root, takefocus=True)
        self.tabs.pack(fill="both", expand=True, padx=24, pady=(0, 0))
        panes=[]
        for name in ("Task", "Models & privacy", "Learned workflows", "History", "Voice"):
            pane=ttk.Frame(self.tabs, padding=20)
            panes.append(pane)
            self.tabs.add(pane, text=name)
        self.task_panel(panes[0])
        self.model_panel(self.scroll_pane(panes[1]))
        self.skills_panel(panes[2])
        self.history_panel(panes[3])
        self.voice = VoicePanel(self, self.scroll_pane(panes[4]))
        footer = tk.Frame(self.root, bg=BG, padx=24, pady=10)
        footer.pack(fill="x", side="bottom", before=self.tabs)
        footer.columnconfigure(0, weight=1)
        footer.columnconfigure(1, weight=2)
        status_label = tk.Label(footer, textvariable=self.status, bg=BG, fg=BLUE,
                                font=("Segoe UI Semibold", 10), anchor="w", justify="left")
        status_label.grid(row=0, column=0, sticky="ew", padx=(0, 12))
        meter_label = tk.Label(footer, textvariable=self.meter, bg=BG, fg=MUTED,
                               font=("Segoe UI", 9), anchor="e", justify="right")
        meter_label.grid(row=0, column=1, sticky="ew")
        footer.bind("<Configure>", lambda e: (status_label.configure(wraplength=max(130,e.width//3-30)),
                                               meter_label.configure(wraplength=max(260,e.width*2//3-35))))

    @staticmethod
    def scroll_pane(pane):
        """Keep settings reachable on short / high-DPI windows without hiding consent."""
        canvas = tk.Canvas(pane, background=PANEL, highlightthickness=0, borderwidth=0)
        rail = ttk.Scrollbar(pane, orient="vertical", command=canvas.yview)
        content = ttk.Frame(canvas)
        window = canvas.create_window((0, 0), window=content, anchor="nw")
        canvas.configure(yscrollcommand=rail.set)
        canvas.bind("<MouseWheel>", lambda e: canvas.yview_scroll(-1 if e.delta > 0 else 1, "units"))
        content.bind("<Configure>", lambda _: canvas.configure(scrollregion=canvas.bbox("all")))
        canvas.bind("<Configure>", lambda event: canvas.itemconfigure(window, width=event.width))
        # Scope wheel events to this page, not the whole application.
        def wheel(event):
            if event.delta:
                canvas.yview_scroll(-1 if event.delta > 0 else 1, "units")
        def bind_wheel(widget):
            if not isinstance(widget, (ttk.Combobox, ttk.Entry, tk.Entry, tk.Text)):
                widget.bind("<MouseWheel>", wheel, add="+")
            for child in widget.winfo_children():
                bind_wheel(child)
        content.after_idle(lambda: bind_wheel(content) if content.winfo_exists() else None)
        rail.pack(side="right", fill="y")
        canvas.pack(side="left", fill="both", expand=True)
        return content

    def task_panel(self,pane):
        scope = ttk.Frame(pane)
        scope.pack(fill="x")
        scope.columnconfigure(1, weight=1)
        ttk.Label(scope, text="Workspace", style="Section.TLabel").grid(row=0,column=0,sticky="w",padx=(0,12))
        ttk.Entry(scope,textvariable=self.workspace).grid(row=0,column=1,sticky="ew")
        ttk.Button(scope,text="Browse…",command=self.pick_workspace).grid(row=0,column=2,padx=(8,0))
        ttk.Label(scope,text="Scope",style="Section.TLabel").grid(row=1,column=0,sticky="w",pady=(9,0))
        ttk.Button(scope,textvariable=self.target,command=self.choose_scope).grid(row=1,column=1,sticky="w",pady=(9,0))
        ttk.Separator(pane).pack(fill="x",pady=8)
        ttk.Label(pane,text="Task instruction",style="Section.TLabel").pack(anchor="w",pady=(0,6))
        row=ttk.Frame(pane)
        row.pack(fill="x")
        self.task_input=ttk.Entry(row,textvariable=self.task)
        self.task_input.bind("<Key>",self.begin)
        self.task_input.pack(side="left",fill="x",expand=True)
        self.run_button=ttk.Button(row,text="Run task",style="Primary.TButton",command=self.run_task)
        self.run_button.pack(side="left",padx=(8,0))
        ttk.Button(row,text="Open workflow…",command=self.pick_graph).pack(side="left",padx=(8,0))
        ttk.Button(row,text="Objective checkpoint…",command=self.research_checkpoint).pack(side="left",padx=(8,0))
        row=ttk.Frame(pane)
        row.pack(fill="x",pady=(8,12))
        ttk.Checkbutton(row,text="Live",variable=self.live).pack(side="left",padx=(0,10))
        ttk.Checkbutton(row,text="Model fallback",variable=self.cloud).pack(side="left")
        ttk.Checkbutton(row,text="Plan objective",variable=self.objective_mode).pack(side="left")
        ttk.Checkbutton(row,text="Discover apps (read-only)",variable=self.auto_discovery).pack(side="left")
        ttk.Checkbutton(row,text="Offer skill storage",variable=self.learn).pack(side="left",padx=(10,0))
        ttk.Label(row,text="Ask me").pack(side="left",padx=(10,4))
        ttk.Combobox(row,textvariable=self.approvals,values=list(APPROVALS),state="readonly",width=22).pack(side="left")
        self.cancel_button=ttk.Button(row,text="Cancel",command=self.cancel,state="disabled")
        self.cancel_button.pack(side="right")
        self.pause_button=ttk.Button(row,text="Pause at review",command=self.pause,state="disabled")
        self.pause_button.pack(side="right",padx=6)
        body=ttk.Panedwindow(pane,orient="horizontal")
        body.pack(fill="both",expand=True)
        timeline, review=ttk.Frame(body,padding=(0,0,10,0)), ttk.Frame(body,padding=(10,0,0,0))
        body.add(timeline,weight=2)
        body.add(review,weight=3)
        ttk.Label(timeline,text="Activity",style="Section.TLabel").pack(anchor="w",pady=(0,8))
        self.timeline=self.table(timeline,("Elapsed","Route","Event"),(65,77,200))
        ttk.Label(review,text="Consent & inspection",style="Section.TLabel").pack(anchor="w",pady=(0,8))
        controls=ttk.Frame(review)
        controls.pack(side="bottom",fill="x",pady=(10,0))
        self.allow=ttk.Button(controls,text="Approve once",style="Primary.TButton",command=lambda:self.reply(True),state="disabled")
        self.allow.pack(side="left")
        self.deny=ttk.Button(controls,text="Decline",command=lambda:self.reply(False),state="disabled")
        self.deny.pack(side="left",padx=6)
        diagnostic_batch=ttk.Button(controls,text="JSON batch…",command=self.legacy)
        def toggle_batch(*_):
            if self.diagnostics.get():
                diagnostic_batch.pack(side="right")
            else:
                diagnostic_batch.pack_forget()
        self.diagnostics.trace_add("write",toggle_batch)
        self.review=tk.Text(review,bg=FIELD,fg=FG,wrap="word",relief="flat",font=("Consolas",10),
                            height=8,padx=14,pady=12,state="disabled",highlightthickness=1,
                            highlightbackground=BORDER,selectbackground=PRESSED,insertbackground=FG)
        rail=ttk.Scrollbar(review,command=self.review.yview)
        rail.pack(side="right",fill="y")
        self.review.configure(yscrollcommand=rail.set)
        self.review.pack(fill="both",expand=True)
        self.show("No approval pending.")

    def model_panel(self,pane):
        pane.columnconfigure(1,weight=1)
        ttk.Label(pane,text="Models & privacy",style="Heading.TLabel").grid(row=0,column=0,sticky="w",pady=(0,12))
        self.needed=tk.StringVar()
        ttk.Label(pane,textvariable=self.needed,foreground="#ffd08a",wraplength=560).grid(row=0,column=1,sticky="w",pady=(0,12))
        for i,(label,key) in enumerate(PROFILES.items(),1):
            ttk.Label(pane,text=label).grid(row=i,column=0,sticky="w",padx=(0,12),pady=4)
            ttk.Entry(pane,textvariable=self.fields[key]).grid(row=i,column=1,sticky="ew",pady=4)
        base=len(PROFILES)+1
        buttons=ttk.Frame(pane)
        buttons.grid(row=base,column=1,sticky="w",pady=(8,14))
        ttk.Button(buttons,text="Save configuration",command=self.save_profile).pack(side="left")
        ttk.Button(buttons,text="Inspect perception configuration",command=lambda:self.start(["vision-providers"])).pack(side="left",padx=8)
        ttk.Label(pane,text="Credentials",style="Section.TLabel").grid(row=base+1,column=0,sticky="w",pady=(0,6))
        self.key_slot=tk.StringVar(value="Planning gateway")
        ttk.Combobox(pane,textvariable=self.key_slot,values=list(KEYS),state="readonly").grid(row=base+2,column=0,sticky="ew",padx=(0,12))
        row=ttk.Frame(pane)
        row.grid(row=base+2,column=1,sticky="ew")
        self.key_entry=ttk.Entry(row,show="•")
        self.key_entry.pack(side="left",fill="x",expand=True)
        ttk.Button(row,text="Save key",command=lambda:self.credential(False)).pack(side="left",padx=6)
        ttk.Button(row,text="Remove key",command=lambda:self.credential(True)).pack(side="left")
        for i,(label,flag) in enumerate([
            ("Permit screenshot uploads. Live asks once for each window in a session, Careful before each upload",self.upload),
            ("Save timing and verification summaries",self.retain),
            ("Show runtime diagnostics during this session",self.diagnostics),
        ],base+3):
            ttk.Checkbutton(pane,text=label,variable=flag).grid(row=i,column=0,columnspan=2,sticky="w",pady=4)
        base+=6
        ttk.Label(pane,text="Apps Live may always use",style="Section.TLabel").grid(row=base,column=0,sticky="w",pady=(14,6))
        row=ttk.Frame(pane)
        row.grid(row=base+1,column=0,columnspan=2,sticky="ew")
        self.allowed_list=tk.Listbox(row,height=5,bg=FIELD,fg=FG,relief="flat",selectbackground=PRESSED,exportselection=False)
        self.allowed_list.pack(side="left",fill="x",expand=True)
        ttk.Button(row,text="Remove",command=self.forget_app).pack(side="left",padx=8)
        ttk.Button(row,text="Forget learned routes",command=self.forget_routes).pack(side="left")
        ttk.Label(pane,text="You add an app here by choosing \"Always allow this app\" when Live asks. Command windows, password managers, banking and Windows settings always ask. Learned routes hold only app names and the names of their buttons.",
                  style="Muted.TLabel",wraplength=700).grid(row=base+2,column=0,columnspan=2,sticky="w",pady=(6,0))
        self.show_allowed()

    def show_allowed(self):
        self.allowed_shown=self.allowed.read()
        self.allowed_list.delete(0,"end")
        for app in self.allowed_shown:
            self.allowed_list.insert("end",f'{plain_name(app["name"])}  ·  {plain_name(app["id"].split(":",1)[-1],400)}')

    def forget_routes(self):
        """Ways through programs that worked. Live only gets them as hints."""
        try:
            for path in (self.data/"live-routes").glob("*.route"):
                path.unlink()
        except OSError as error:
            self.status.set(str(error))
            return
        self.status.set("Learned routes were forgotten")

    def forget_app(self):
        chosen=self.allowed_list.curselection()
        if not chosen:
            return
        try:
            self.allowed.remove(self.allowed_shown[chosen[0]]["id"])
        except (OSError,ValueError) as error:
            self.status.set(str(error))
            self.show_allowed()
            return
        self.show_allowed()
        # A running session was started with the old list.
        if self.live_session and self.process:
            self.cancel()

    def skills_panel(self,pane):
        ttk.Label(pane,text="Recipes in the selected workspace cache",style="Heading.TLabel").pack(anchor="w",pady=(0,8))
        row=ttk.Frame(pane)
        row.pack(fill="x",pady=(0,8))
        for label,action in (("Load library",lambda:self.skill(False)),("Inspect selected",self.inspect_skill),
                             ("Delete selected",lambda:self.skill(True))):
            ttk.Button(row,text=label,command=action).pack(side="left",padx=(0,6))
        self.skills=self.table(pane,("Route","Operations","Parameter slots"),(105,300,450))

    def history_panel(self,pane):
        ttk.Label(pane,text="Local execution summaries",style="Heading.TLabel").pack(anchor="w",pady=(0,8))
        ttk.Button(pane,text="Clear history",command=self.clear_history).pack(anchor="w",pady=(0,8))
        self.history_table=self.table(pane,("UTC","Result","Verification events","Elapsed"),(230,170,145,150))

    @staticmethod
    def table(pane,headings,widths):
        row=ttk.Frame(pane)
        row.pack(fill="both",expand=True)
        tree=ttk.Treeview(row,columns=headings,show="headings",selectmode="browse")
        for title,width in zip(headings,widths):
            tree.heading(title,text=title)
            tree.column(title,width=width,stretch=title==headings[-1])
        row.columnconfigure(0, weight=1)
        row.rowconfigure(0, weight=1)
        scrollbar=ttk.Scrollbar(row,command=tree.yview)
        scrollbar.grid(row=0,column=1,sticky="ns")
        horizontal=ttk.Scrollbar(row,orient="horizontal",command=tree.xview)
        horizontal.grid(row=1,column=0,sticky="ew")
        tree.configure(yscrollcommand=scrollbar.set,xscrollcommand=horizontal.set)
        tree.grid(row=0,column=0,sticky="nsew")
        return tree
    def pick_workspace(self):
        path=filedialog.askdirectory(mustexist=True,parent=self.root)
        if path:
            self.workspace.set(path)

    def choose_scope(self):
        if self.process:
            return
        dialog=tk.Toplevel(self.root)
        dialog.title("Task scope")
        dialog.transient(self.root)
        dialog.resizable(False,False)
        pane=ttk.Frame(dialog,padding=18)
        pane.pack(fill="both",expand=True)
        ttk.Label(pane,text="Choose an execution scope",style="Heading.TLabel").pack(anchor="w",pady=(0,8))

        def use_files():
            self.route_offer=None
            self.target.set("Workspace files")
            dialog.destroy()

        def add_files():
            if not (self.objective_mode.get() and self.cloud.get() and self.route_offer
                    and {"browser","desktop"}&set(self.route_offer)):
                self.status.set("Select a page or window with objective planning first, then add workspace files")
                return
            self.set_task_scope("filesystem",{"label":"Selected workspace"})
            dialog.destroy()

        def use_browser():
            url=simpledialog.askstring("Web page","Page address. A public https:// site opens in a private session that never signs in.",parent=dialog)
            if not url:
                return
            url=url.strip()
            try:
                parts=urlsplit(url)
                local=parts.scheme=="http" and parts.port is not None and parts.port>=1024 and parts.netloc==f"127.0.0.1:{parts.port}"
                public=parts.scheme=="https" and parts.hostname and parts.netloc==parts.hostname and "." in parts.hostname
            except ValueError:
                local=public=False
            if not (local or public):
                self.status.set("Enter an https:// site, or a page on this computer with its port, such as http://127.0.0.1:8000/")
                return
            if public and not (self.objective_mode.get() and self.cloud.get()):
                self.status.set("Enable objective planning and model access for a public website")
                return
            if not parts.path:
                url+="/"
            title=simpledialog.askstring("Web page","Expected page title (optional)",parent=dialog) or ""
            python=str(Path(sys.executable).with_name("python.exe"))
            self.set_task_scope("browser",{"label":parts.hostname if public else "Selected browser page","origin":f"{parts.scheme}://{parts.netloc}",
                                            "url":url,"expected_title":title.strip(),"python":python})
            dialog.destroy()

        def use_public():
            if not (self.objective_mode.get() and self.cloud.get()):
                self.status.set("Enable objective planning and model access for public research")
                return
            addresses=simpledialog.askstring("Public research", "Enter one to three exact HTTPS addresses separated by spaces",parent=dialog)
            if not addresses:
                return
            urls=addresses.split()
            try:
                parts=[urlsplit(url) for url in urls]
                valid=(1<=len(urls)<=3 and len(set(urls))==len(urls) and all(
                    p.scheme=="https" and p.hostname and p.netloc==p.hostname and "." in p.hostname
                    and p.path.startswith("/") and not p.fragment for p in parts))
            except ValueError:
                valid=False
            if not valid:
                self.status.set("Enter distinct public HTTPS addresses with an explicit path")
                return
            self.set_task_scope("public_research",{"urls":urls,"python":str(Path(sys.executable).with_name("python.exe"))})
            dialog.destroy()

        def use_native(source=False):
            if source and not (self.objective_mode.get() and self.cloud.get()):
                self.status.set("Enable objective planning for a separate Windows source")
                return
            self.window_scope_role = "desktop_source" if source else "desktop"
            dialog.destroy()
            self.start(["adaptive","--operator-windows"])

        def use_public_discovery(discover_destination=False):
            if not (self.objective_mode.get() and self.cloud.get()):
                self.status.set("Enable objective planning and model access for public discovery")
                return
            self.set_task_scope("public_research",{"discover":True,"discover_destination":discover_destination,
                               "python":str(Path(sys.executable).with_name("python.exe"))})
            dialog.destroy()

        def use_app_discovery():
            if not (self.objective_mode.get() and self.cloud.get()):
                self.status.set("Enable objective planning and model access for application discovery")
                return
            self.route_offer={"discover_app":True}
            self.target.set("Discover an installed Windows application")
            dialog.destroy()

        def use_installed():
            name=simpledialog.askstring("Installed Windows application","Application display name",parent=dialog)
            if name and name.strip():
                self.route_offer={"launch_app":name.strip()}
                self.target.set(name.strip())
                dialog.destroy()

        for title,action in (("Workspace files",use_files),("Add workspace files to this task",add_files),("Web page",use_browser),("Public research pages",use_public),
                             ("Discover public sources",use_public_discovery),("Discover installed application",use_app_discovery),
                             ("Discover sources and destination app",lambda:use_public_discovery(True)),
                             ("Windows window",use_native),("Add read-only Windows source",lambda:use_native(True)),
                             ("Installed Windows application",use_installed)):
            ttk.Button(pane,text=title,command=action).pack(fill="x",pady=3)

    def set_task_scope(self, route, offer):
        selected = dict(self.route_offer or {}) if self.objective_mode.get() and self.cloud.get() else {}
        selected.pop("launch_app",None)
        selected.pop("discover_app",None)
        if route=="public_research":
            selected={k:v for k,v in selected.items() if k=="desktop" and not offer.get("discover_destination")}
        elif route=="desktop" and selected.get("public_research",{}).get("discover_destination"):
            selected.pop("public_research",None)
        elif route!="desktop":
            selected.pop("public_research",None)
        if route == "browser":
            selected.pop("desktop_source", None)
        elif route == "filesystem":
            selected.pop("desktop_source", None)
        elif route == "desktop_source":
            selected.pop("browser", None)
            selected.pop("filesystem", None)
        selected[route] = offer
        self.route_offer = selected
        self.target.set(" + ".join(
            ("Discover sources and destination" if value.get("discover_destination") else
             "Discover public sources" if value.get("discover") else f'{len(value["urls"])} public pages') if key=="public_research" else
            ("Source: " if key=="desktop_source" else "")+value["label"]
            for key,value in selected.items()))

    def select_window(self, windows):
        role = self.window_scope_role
        self.window_scope_role = "desktop"
        choices = [w for w in windows if w["name"].strip() and w["class"].strip()
                   and all(ch.isprintable() for ch in w["name"] + w["class"])]
        if not choices:
            self.status.set("No open Windows application found")
            return
        dialog = tk.Toplevel(self.root)
        dialog.title("Choose a Windows application")
        dialog.transient(self.root)
        dialog.grab_set()
        pane = ttk.Frame(dialog,padding=18)
        pane.pack(fill="both",expand=True)
        listing = tk.Listbox(pane,width=76,height=min(len(choices),12),exportselection=False)
        listing.pack(fill="both",expand=True)
        for window in choices:
            listing.insert("end",f'{window["name"]}  ·  {window["class"]}  ·  {window["pid"]}')

        def use_window(_event=None):
            selected = listing.curselection()
            if not selected:
                return
            window = choices[selected[0]]
            self.set_task_scope(role,{"label":window["name"],"window":{
                key:window[key] for key in ("pid","class","name")}})
            self.status.set("Windows application selected")
            dialog.destroy()

        ttk.Button(pane,text="Use selected application",command=use_window).pack(anchor="e",pady=(8,0))
        listing.bind("<Return>",use_window)
        listing.bind("<Double-Button-1>",use_window)
        listing.focus_set()

    def scope(self):
        if not self.workspace.get().strip():
            raise ValueError("Choose a workspace directory")
        workspace=Path(self.workspace.get()).resolve(strict=True)
        if not workspace.is_dir():
            raise ValueError("The workspace must be a directory")
        fingerprint=hashlib.sha256(os.path.normcase(str(workspace)).encode()).hexdigest()
        cache=self.data/"skills"/fingerprint
        if cache.is_relative_to(workspace) or workspace.is_relative_to(cache):
            raise ValueError("Choose a workspace separate from OpenDive data")
        cache.mkdir(parents=True,exist_ok=True)
        return [str(workspace),str(cache)]

    def profile(self):
        return {key:field.get().strip() for key,field in self.fields.items() if field.get().strip()}

    def validated_profile(self):
        try:
            return self.checked_profile()
        except RecursionError:
            raise ValueError("A saved profile is nested too deeply") from None

    def checked_profile(self):
        profile=self.profile()
        def check_endpoint(value):
            parts=urlsplit(value)
            if parts.username or parts.password or parts.query or parts.fragment:
                raise ValueError("Enter an endpoint without credentials, a query or a fragment")
        if "OPENDIVE_OBJECTIVE_CALL_LIMIT" in profile and not re.fullmatch(r"[0-3]",profile["OPENDIVE_OBJECTIVE_CALL_LIMIT"]):
            raise ValueError("Objective planning calls must be between 0 and 3")
        if "OPENDIVE_RESEARCH_RECOVERY_CALLS" in profile and not re.fullmatch(r"[0-2]",profile["OPENDIVE_RESEARCH_RECOVERY_CALLS"]):
            raise ValueError("Extra research recovery calls must be between 0 and 2")
        limit = profile.setdefault("OPENDIVE_VISION_CALL_LIMIT", "2")
        if not re.fullmatch(r"[0-9]{1,3}", limit) or int(limit) > 100:
            raise ValueError("Remote vision calls per task must be between 0 and 100")
        if "OPENDIVE_PLANNING_ENDPOINT" in profile:
            check_endpoint(profile["OPENDIVE_PLANNING_ENDPOINT"])
        for name,key in (("Acceptance output","OPENDIVE_ACCEPTANCE_OUTPUT"),("Workflow output","OPENDIVE_WORKFLOW_OUTPUT")):
            if profile.get(key,"auto") not in {"auto","json_object","json_schema"}:
                raise ValueError(f"{name} must be auto, json_object or json_schema")
        if profile.get("OPENDIVE_LIVE_EFFORT","low") not in {"none","minimal","low","medium","high"}:
            raise ValueError("Live thinking must be none, minimal, low, medium or high")
        if not re.fullmatch(r"\d+(\.\d+)?\s*,\s*\d+(\.\d+)?",profile.get("OPENDIVE_LIVE_PRICES","0,0")):
            raise ValueError("Enter Live prices as two numbers, for example 0.30,2.50")
        if "OPENDIVE_ESCALATION_CONFIG" in profile:
            settings=settings_text(profile,"OPENDIVE_ESCALATION_CONFIG","The reasoning escalation")
            limits={"max_calls":(1,2),"failure_threshold":(1,3),"input_tokens":(512,65536),
                    "output_tokens":(32,8192),"input_microusd_per_million":(0,2**53),
                    "output_microusd_per_million":(0,2**53),"budget_microusd":(0,2**53)}
            if (not isinstance(settings,dict) or set(settings)!=set(limits)|{"endpoint","model"}
                    or any(type(settings[key]) is not int or not low<=settings[key]<=high
                           for key,(low,high) in limits.items())
                    or any(not isinstance(settings[key],str) or not settings[key].strip()
                           for key in ("endpoint","model"))):
                raise ValueError("Enter a reasoning escalation endpoint, model, token limits, rates and budget")
            check_endpoint(settings["endpoint"])
            parts=urlsplit(settings["endpoint"])
            if not parts.hostname or not (parts.scheme=="https" or
                    (parts.scheme=="http" and parts.hostname in {"127.0.0.1","::1"})):
                raise ValueError("Reasoning escalation requires HTTPS or literal loopback HTTP")
        if "OPENDIVE_VISION_CONFIG" in profile:
            settings=settings_text(profile,"OPENDIVE_VISION_CONFIG","The remote vision profile")
            fields={"provider","model","endpoint","timeout_ms","max_image_side","effort","detail","structured_schema","streaming"}
            if not isinstance(settings,dict) or "primary" not in settings or settings.keys()-{"primary","fallback"}:
                raise ValueError("Enter a primary vision profile and an optional fallback")
            for name,value in settings.items():
                if name=="fallback" and value is None:
                    continue
                if (not isinstance(value,dict) or value.keys()-fields or
                        any(isinstance(field,(dict,list)) for field in value.values())):
                    raise ValueError("Use the vision profile fields. Save API keys in Credential Manager.")
                if any(not isinstance(value.get(field),str) or not value[field].strip() for field in ("provider","model")):
                    raise ValueError(f"The {name} vision profile needs a provider and a model")
                if value.get("endpoint") is not None:
                    if not isinstance(value["endpoint"],str):
                        raise ValueError("Enter the vision endpoint as a URL")
                    check_endpoint(value["endpoint"])
        return profile

    def save_profile(self):
        try:
            profile=self.validated_profile()
            save(self.data/"providers.json",profile)
            self.status.set("Provider settings saved")
            if self.live_waiting:
                self.open_live()
        except (OSError,ValueError) as error:
            self.status.set(str(error))

    def credential(self,delete):
        try:
            target=self.vault.target(KEYS[self.key_slot.get()],self.validated_profile())
            if delete:
                if not messagebox.askyesno("Remove key","Remove the selected provider credential?",parent=self.root):
                    return
                self.vault.delete(target)
                older=older_target(KEYS[self.key_slot.get()],self.validated_profile())
                if KEYS[self.key_slot.get()] in VISION_KEYS and older!=target:
                    self.vault.delete(older)
            else:
                self.vault.write(target,self.key_entry.get())
            self.status.set("Credential Manager updated")
            if self.live_waiting:
                self.open_live()
        except (OSError,ValueError) as error:
            self.status.set(str(error))
        finally:
            self.key_entry.delete(0,"end")

    def environment(self,models,stopper):
        reserved=set(PROFILES.values())|set(KEYS.values())|{"OPENAI_API_KEY","OPENDIVE_VISION_MODEL",
            "OPENDIVE_OPERATOR_PROTOCOL","OPENDIVE_OPERATOR_SESSION","OPENDIVE_OPERATOR_CANCEL_EVENT","OPENDIVE_BLOCK_VISUAL_UPLOAD",
            "GEMINI_API_KEY","GOOGLE_API_KEY"}
        env={key:value for key,value in os.environ.items() if key.upper() not in reserved}
        profile=self.validated_profile()
        env.update(profile,OPENDIVE_OPERATOR_PROTOCOL="2",OPENDIVE_OPERATOR_SESSION=uuid.uuid4().hex,
                   OPENDIVE_OPERATOR_CANCEL_EVENT=stopper.name)
        if not self.upload.get():
            env["OPENDIVE_BLOCK_VISUAL_UPLOAD"]="1"
        if models:
            for key in set(KEYS.values()) - {VOICE_KEY}:
                value=self.vault.read(self.vault.target(key,profile))
                if not value and key in VISION_KEYS and older_target(key,profile)!=self.vault.target(key,profile):
                    value=self.vault.read(older_target(key,profile))
                if value:
                    env[key]=value
            # The same Google key also covers pictures. Live asks once for each window before one is sent, Careful each time.
            planning=env.get("OPENDIVE_PLANNING_API_KEY")
            if planning and urlsplit(profile.get("OPENDIVE_PLANNING_ENDPOINT","")).hostname=="generativelanguage.googleapis.com":
                env.setdefault("OPENDIVE_GEMINI_API_KEY",planning)
        return env

    def set_voice_draft(self, instruction, timestamp):
        self.task.set(instruction)
        self.voice_draft_origin = (instruction, timestamp) if timestamp is not None else None
        self.tabs.select(0)

    def research_checkpoint(self):
        auto_discovery = not self.route_offer and self.auto_discovery.get() and self.objective_mode.get() and self.cloud.get()
        if self.process or not (auto_discovery or self.route_offer and "public_research" in self.route_offer):
            self.status.set("Choose public research or enable automatic read-only objective discovery")
            return
        dialog=tk.Toplevel(self.root)
        dialog.title("Read-only objective checkpoint" if auto_discovery else "Research checkpoint")
        dialog.transient(self.root)
        ttk.Label(dialog,text="Checkpoint name").pack(anchor="w",padx=16,pady=(12,4))
        name=ttk.Entry(dialog,width=32)
        name.pack(fill="x",padx=16)
        def use(mode):
            file=name.get().strip()
            if not re.fullmatch(r"[A-Za-z0-9_-]{1,64}",file):
                self.status.set("Use letters, digits, hyphens or underscores for the checkpoint name")
                return
            dialog.destroy()
            self.run_task({"mode":mode,"name":f"{file}.json"})
        pause_label="Pause after first verified stage" if auto_discovery else "Pause before output"
        for title,mode in ((pause_label,"pause"),("Resume checkpoint","resume")):
            ttk.Button(dialog,text=title,command=lambda mode=mode:use(mode)).pack(anchor="w",padx=16,pady=4)
        name.focus_set()

    def say(self,instruction,origin=None):
        """Give a Live session its next words. They start, continue or correct the work."""
        if not self.live_session or not self.process or self.stopping:
            return
        # Whatever was under review came from the earlier words. Starting Live is
        # still the person's to approve, and these words wait for it.
        if not (self.pending and self.pending["prompt"].startswith(START)):
            self.pending=None
            self.buttons()
            self.show("")
        self.instruction_started=origin
        self.working,self.halted,self.said_at=True,False,time.monotonic()
        self.line("You",instruction[:200])
        self.status.set("Working")
        self.bar.tell("Thinking",instruction[:60])
        pass_foreground()
        self.send({"say":" ".join(instruction.split())})

    def open_live(self):
        """Show the small bar with Live on. This starts no task, sends nothing and opens no microphone."""
        self.bar_first=True
        slot="Planning gateway"
        try:
            self.validated_profile()
            saved=load(self.data/"providers.json",{})
            missing,slot=live_missing(saved,lambda name:bool(self.vault.read(self.vault.target(KEYS[name],saved))))
            problem="Live still needs: "+", ".join(missing)+". Enter and save it here." if missing else ""
        except (OSError,ValueError) as error:
            problem=f"Live cannot use the saved settings: {error}"
        self.live_waiting=bool(problem)
        self.needed.set(problem)
        if problem:
            self.status.set(problem)
            self.key_slot.set(slot)
            self.tabs.select(1)
            self.show_window()
            return
        self.cloud.set(True)
        self.live.set(True)
        self.status.set("Live is ready. Type in the small bar, or press Talk there.")
        self.bar.tell("Ready",self.trouble or "type below, or press Talk")
        self.bar.show()
        if self.root.state()=="withdrawn":
            self.root.iconify()

    def opened_again(self):
        """The Live shortcut was used while this copy is open."""
        if self.live_waiting:
            self.show_window()
            return
        # Opening it again asks for Live, also after it was switched off.
        if not self.live.get():
            self.live.set(True)
        self.bar.show()
        # Coming to the front would take the keyboard from a task that is under way.
        if not self.process:
            self.show_window()

    def not_started(self,text):
        self.status.set(text)
        if self.bar_first:
            # The main window, which holds the full text, may be minimised.
            self.bar.tell("Not started",text)
            if not self.process:
                self.show_window()

    def begin(self,_event):
        """When the person began to type. A yes only answers a question that was there by then."""
        if not self.task.get():
            self.began=time.monotonic()

    def notice(self,text):
        """Something to tell the person, while the state stays as it is."""
        self.line("Live",text)
        self.status.set(text)
        self.bar.tell(self.bar.state,text)

    def answer_with(self,words,began):
        """Typed and spoken words are read the same way. True if they were a stop, a yes or a no."""
        kind=read_words(words)
        if kind is None:
            return False
        self.line("You",words[:80])
        live=self.live_session and self.process is not None and not self.stopping
        pending=self.pending if live else None
        own=self.bar.own is not None and self.bar.asked==-1
        if kind=="stop":
            if own:
                self.bar.answer(False)
            self.cancel(True)
            self.bar.tell("Stopped","")
        elif kind=="yes":
            # Words that began before a question was on screen cannot allow it, nor can they allow what is not shown.
            if pending and not self.paused and began is not None and began>max(self.asked_at,self.bar.shown_at) and self.bar.whole:
                self.reply(True)
            elif not pending and own and began is not None and began>self.bar.shown_at:
                self.bar.answer(True)
            elif pending and not self.bar.whole:
                self.notice("Read the whole question in the main window (☰) and answer it there.")
            else:
                self.notice("Please answer the question that is shown now." if pending or own else "No question is open.")
        elif pending:
            self.reply(False)
        elif own:
            self.bar.answer(False)
        elif live and self.working:
            self.halt()
        elif live and plain_words(words)[:1]==["cancel"]:
            self.cancel(True)
        else:
            self.notice("Nothing is under way.")
        return True

    def halt(self):
        """No, with no question open: end this instruction. The Live session stays on."""
        process,self.halting,self.halted=self.process,object(),True
        mark=self.halting
        self.status.set("Stopping this instruction. Live stays on.")
        self.line("Live","You said no, so this instruction ends")
        self.bar.tell("Stopped","this instruction. Live stays on.")
        self.send({"halt":True})
        def late():
            # It did not end. Then all of it stops.
            if self.halting is mark and self.process is process and not self.stopping:
                self.line("Live","The instruction did not end, so Live was stopped")
                self.cancel()
        self.root.after(HALT_MS,late)

    def run_live(self,instruction,origin=None,began=None):
        """Words for Live. origin is when they were spoken, began when they were typed."""
        if instruction and self.answer_with(instruction,origin if began is None else began):
            self.task.set("")
            return
        if len(instruction.encode())>4096:
            self.not_started("Enter an instruction of up to 4096 bytes")
            return
        if self.live_session and self.process:
            if instruction:
                self.say(instruction,origin)
                self.task.set("")
            return
        if self.process:
            self.not_started("Wait for the current task to end, then start Live")
            return
        if not self.cloud.get():
            self.not_started("Live needs a model. Turn on Model fallback.")
            return
        offer=self.route_offer or {}
        if set(offer)-{"browser","desktop"} or len(offer)>1:
            self.not_started("Live works in one page or one window. With neither selected, name the application to open.")
            return
        request={"stay":True,"visible":True,"strict":APPROVALS[self.approvals.get()]=="strict","operator_pid":os.getpid(),
                 "allowed":[app["id"] for app in self.allowed.read()],"routes":str(self.data/"live-routes"),**offer}
        if instruction:
            request["intent"]=" ".join(instruction.split())
        self.start(["adaptive","--operator-live"],initial=request,workflow=True)
        if self.process:
            self.task.set("")
            self.closed_question=0
            self.working,self.said_at=bool(instruction),time.monotonic()
            self.bar.tell("Thinking" if instruction else "Working","" if instruction else "getting ready")
            self.bar.show()
        else:
            self.not_started(self.status.get())

    def remember(self,name,value):
        self.preferences[name]=value
        try:
            save(self.data/"preferences.json",self.preferences)
        except OSError as error:
            self.status.set(str(error))

    def heard(self,phrase,started):
        """Finished words from the microphone: an answer, a stop, or what to do."""
        self.run_live(phrase,started)

    def live_switched(self,*_):
        """Without Live there is no bar, and its shortcuts are free for other programs."""
        if self.live.get():
            if self.bar.place is not None:
                self.bar.show()
        elif not self.live_session:
            self.put_away()

    def put_away(self):
        if self.voice.controls and self.voice.controls.direct.is_set():
            self.voice.stop()
        self.bar.hide()

    def toggle_talk(self):
        self.voice.toggle()

    def show_window(self):
        self.root.deiconify()
        self.root.lift()

    def watch_bar(self):
        try:
            self.bar.poll()
            if self.once and self.once.asked():
                self.opened_again()
        except Exception as error:
            self.broken("bar",error)
        finally:
            self.root.after(40,self.watch_bar)

    def run_task(self,checkpoint=None):
        instruction=self.task.get().strip()
        if self.live_session or (self.live and self.live.get() and checkpoint is None):
            began,self.began=self.began,None
            self.run_live(instruction,began=began)
            return
        if not instruction or len(instruction.encode())>4096:
            self.status.set("Enter an instruction of 1 to 4096 bytes")
            return
        request={"intent":instruction,"learn":self.learn.get(),"confirmation":"strict"}
        if checkpoint is not None:
            request["checkpoint"]=checkpoint
        if self.route_offer and "desktop_source" in self.route_offer and "desktop" not in self.route_offer:
            self.status.set("Select the destination Windows window for this objective")
            return
        if self.objective_mode.get() and self.cloud.get() and self.route_offer:
            if set(self.route_offer)<={"filesystem","browser","desktop"}:
                request["confirmation"]=APPROVALS[self.approvals.get()]
            self.scoped_start(["adaptive","--operator-objective"],initial={**request,**self.route_offer,"mode":"goal"},workflow=True)
        elif self.route_offer:
            if any(key in self.route_offer for key in ("launch_app","discover_app","desktop_source","public_research")):
                self.status.set("Enable objective planning and model access for the selected scopes")
                return
            self.scoped_start(["adaptive","--operator-objective"],initial={**request,**self.route_offer,"mode":"route"},workflow=True)
        elif self.auto_discovery.get():
            if not (self.objective_mode.get() and self.cloud.get()):
                self.status.set("Enable objective planning and model access to discover apps")
                return
            self.scoped_start(["adaptive","--operator-objective"],initial={**request,"mode":"discover"},workflow=True)
        else:
            # Without a model nothing can be planned, so a task is one exact local command.
            request["confirmation"]=APPROVALS[self.approvals.get()] if self.cloud.get() else "strict"
            self.scoped_start(["adaptive","--operator-objective"],initial={"kind":"natural",**request,"mode":"task"},workflow=True)

    def pick_graph(self):
        path=filedialog.askopenfilename(parent=self.root,filetypes=[("Workflow JSON","*.json")])
        if path:
            self.scoped_start(["adaptive","--operator-workflow"],tail=[path],workflow=True)

    def legacy(self):
        if not self.process:
            Console(tk.Toplevel(self.root),self.binary)

    def skill(self,delete):
        selected=self.skills.selection()
        if delete and not selected:
            self.status.set("Select a recipe first")
            return
        self.scoped_start(["skill","library","delete" if delete else "list"],tail=list(selected) if delete else ())

    def inspect_skill(self):
        selected=self.skills.selection()
        if selected and self.pending:
            # The text beside Approve must be the one that is asked about.
            self.status.set("Answer the open question first")
        elif selected:
            self.show(json.dumps(self.recipes[selected[0]],indent=2,ensure_ascii=True))
            self.tabs.select(0)

    def scoped_start(self,command,tail=(),**options):
        try:
            self.start([*command,*self.scope(),*tail],**options)
        except (OSError,ValueError) as error:
            self.status.set(str(error))

    def start(self,command,initial=None,workflow=False,live_frame=None):
        if self.process:
            return
        stopper=StopEvent()
        models=workflow and self.cloud.get()
        if models:
            command=[*command,"--cloud"]
        try:
            environment=self.environment(models,stopper)
            approval_session=environment["OPENDIVE_OPERATOR_SESSION"]
            process=subprocess.Popen([str(self.binary),*command],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.PIPE,
                                     creationflags=subprocess.CREATE_NO_WINDOW,env=environment)
        except (OSError,ValueError) as error:
            stopper.close()
            self.status.set(str(error))
            return
        self.process,self.stop_event=process,stopper
        self.started=time.monotonic()
        self.instruction_started = None
        if workflow and isinstance(initial,dict) and initial.get("intent"):
            origin,self.voice_draft_origin=self.voice_draft_origin,None
            if origin and origin[0]==initial["intent"] and 0<=self.started-origin[1]<=300:
                self.instruction_started=origin[1]
        self.last_verified_timing=None
        self.workflow=workflow
        self.window_choices=None
        self.ordered_stopped=None
        self.ordered_stop_reason=None
        self.ordered_review=False
        self.live_frame=live_frame
        self.live_cost=None
        self.checks=self.calls=self.bytes=self.tokens=self.usage_reports=0
        self.paused=self.stopping=self.final_verified=self.research_paused=False
        self.working=self.halted=self.attention=False
        self.halting,self.finished_text=None,""
        # A reader of an earlier process that is late writes into its own queue.
        events=self.events=queue.Queue(maxsize=1024)
        self.live_session=command[:2]==["adaptive","--operator-live"]
        self.objective_protocol=command[:2] in (["adaptive","--operator-objective"],["adaptive","--operator-workflow"])
        self.objective_status=None
        self.objective_verified_at=None
        self.objective_checkpoint_saved=False
        self.research_review=None
        self.planning_provider_error=None
        self.timeline.delete(*self.timeline.get_children())
        self.show("")
        self.meter.set("Awaiting runtime events")
        self.status.set("Running")
        self.tabs.select(0)
        self.run_button.configure(state="normal" if self.live_session else "disabled",text="Say" if self.live_session else "Run task")
        self.pause_button.configure(state="normal",text="Pause at review")
        self.cancel_button.configure(state="normal")

        def pump(stream,is_error):
            last_review=0
            try:
                while line := stream.readline(4*1024*1024):
                    if not line.endswith(b"\n"):
                        raise ValueError("incomplete runtime frame")
                    approval=is_error and line.startswith(APPROVAL)
                    if is_error and not approval:
                        events.put(("diagnostic",line.decode("utf-8","replace").strip()))
                    else:
                        event=json.loads(line[len(APPROVAL):] if approval else line)
                        if not isinstance(event,dict):
                            raise ValueError("invalid runtime frame")
                        if approval:
                            last_review=validate_approval_event(event,approval_session,last_review)
                        if event.get("event") == "live_frame_ready":
                            age = event.get("remaining_ms")
                            expiry = time.monotonic() + age / 1000 if type(age) is int and 0 < age <= 20000 else 0
                            events.put(("live_frame", (event, expiry)))
                        else:
                            events.put(("approval" if approval else "event",event))
            except (OSError,ValueError,RecursionError):
                events.put(("fault",None))
            finally:
                stream.close()

        readers=[]
        for stream,is_error in ((process.stdout,False),(process.stderr,True)):
            thread=threading.Thread(target=pump,args=(stream,is_error),daemon=True)
            thread.start()
            readers.append(thread)

        def collect():
            code=process.wait()
            for reader in readers:
                # A program that the engine opened may hold the pipe. The end of the engine is told anyway.
                reader.join(2)
            events.put(("exit",code))
        threading.Thread(target=collect,daemon=True).start()
        self.root.after(35,self.poll)
        if initial is not None:
            self.send(initial)

    def send(self,value):
        try:
            self.process.stdin.write((json.dumps(value,separators=(",",":"))+"\n").encode("ascii"))
            self.process.stdin.flush()
        except (OSError,ValueError):
            self.cancel(True)

    def show(self,text,image_review=None):
        preview=None
        if image_review is not None:
            image=image_review["image"]
            encoded=image["png_base64"]
            received=hashlib.sha256(encoded.encode("ascii")).hexdigest()
            if received != image_review["sha256_base64"]:
                raise ValueError("Visual review image digest mismatch")
            preview=tk.PhotoImage(data=encoded,format="png")
            if (preview.width(),preview.height()) != (image["width"],image["height"]):
                raise ValueError("Visual review image dimensions mismatch")
            ratio=max(1,(preview.width()+639)//640,(preview.height()+479)//480)
            if ratio > 1:
                preview=preview.subsample(ratio)
        self.review.configure(state="normal")
        self.review.delete("1.0","end")
        self.review.insert("end",text)
        self.review_image=preview
        if preview is not None:
            self.review.insert("end","\n\nImage to upload\n")
            self.review.image_create("end",image=preview)
        self.review.configure(state="disabled")

    @staticmethod
    def needs_foreground(request):
        prefix="Approve exact scoped visual operation? "
        prompt=request["prompt"]
        if not prompt.startswith(prefix):
            return False
        try:
            action=json.loads(prompt[len(prefix):])
        except ValueError:
            return False
        return isinstance(action,dict) and action.get("type") in {"desktop_visual_model_image","desktop_visual_click","desktop_visual_watch","desktop_visual_ground_batch"}

    def restore_review_window(self):
        if self.waiting_for_focus:
            self.waiting_for_focus=False
            self.root.deiconify()

    def buttons(self):
        foreground=self.pending and self.needs_foreground(self.pending)
        label="Approve and return to target" if foreground else "Approve once"
        if self.live_session:
            self.bar.ask(self.pending)
            if self.pending:
                self.bar.tell("Your answer","")
        self.allow.configure(text=label,state="normal" if self.pending and not self.paused and not self.stopping else "disabled")
        self.deny.configure(state="normal" if self.pending and not self.stopping else "disabled")

    def reply(self,allow,always=False):
        if not self.pending or self.stopping or (allow and self.paused):
            return
        request=self.pending
        if allow and always and request.get("lasting"):
            try:
                self.allowed.add(request["lasting"])
                self.show_allowed()
            except (OSError,ValueError) as error:
                self.line("Runtime",f"This app could not be remembered: {error}")
        if allow and self.live_frame:
            allow = self.voice.record_screen_reply(self.live_frame, request)
        self.pending=None
        self.buttons()
        self.show("")
        response={"id":request["id"],"allow":allow,"review":request["review"]}
        if allow and self.live_session:
            pass_foreground()
        if allow and self.needs_foreground(request):
            process=self.process
            self.waiting_for_focus=True
            self.status.set("Return to the selected window")
            self.root.iconify()

            def release():
                if self.process is process and not self.stopping:
                    if self.paused:
                        self.cancel()
                    else:
                        self.send(response)

            # Leave foreground selection to the operator and the broker's
            # existing window, frame and witness checks.
            self.root.after(3500,release)
            return
        self.status.set("Executing approved operation" if allow else "Declined")
        if self.live_session:
            self.bar.tell("Working","")
        self.send(response)

    def pause(self):
        if self.process and not self.stopping:
            self.paused=not self.paused
            self.pause_button.configure(text="Resume reviews" if self.paused else "Pause at review")
            self.status.set(("Paused at consent" if self.pending else "Pausing at next consent") if self.paused else "Running")
            self.buttons()

    def cancel(self,emergency=False):
        process=self.process
        # The engine is told before anything else. It does no further step after that.
        if process:
            self.stopping=True
            self.stop_event.signal(self.stop_event.handle)
            def terminate():
                if process.poll() is None:
                    process.terminate()
            self.root.after(STOP_MS if emergency else 2500,terminate)
        if emergency:
            self.voice.stop()
        if not process:
            return
        self.pending=None
        self.bar.tell("Stopped","")
        self.buttons()
        self.show("")
        self.status.set("Stopping. Check any in-flight effects.")

    def close(self):
        self.voice.stop()
        self.closing=True
        self.bar.close()
        if self.process:
            self.cancel()
        else:
            self.root.destroy()

    def line(self,route,text):
        children=self.timeline.get_children()
        if len(children)>=300:
            self.timeline.delete(children[0])
        entry=self.timeline.insert("","end",values=(f"{time.monotonic()-self.started:.2f}s",route,plain_name(text,400)))
        self.timeline.see(entry)

    def event(self,data):
        name=str(data.get("event") or "")
        text=lambda key:str(data.get(key) or "")
        if name.startswith("live_") and self.live_session:
            self.live_event(name,data)
        elif name=="objective_result" and self.live_session:
            pass
        elif name=="objective_result":
            status=data.get("status")
            verified=data.get("objective_verified")
            counts=[data.get(key) for key in
                    ("verified_effects","satisfied_requirements","outstanding_requirements")]
            valid=(isinstance(status,str) and status in OBJECTIVE_STATUS and type(verified) is bool
                   and all(type(value) is int and value>=0 for value in counts)
                   and verified==(status=="fully_verified")
                   and (not verified or (counts[1]>0 and counts[2]==0)))
            if self.objective_status is not None or not valid:
                self.objective_status="blocked"
                self.objective_verified_at=None
                self.objective_checkpoint_saved=False
                self.final_verified=False
                self.line("Runtime","Invalid or repeated objective result")
            else:
                self.objective_status=status
                self.final_verified=verified
                self.objective_verified_at=time.monotonic() if verified else None
                self.objective_checkpoint_saved=(status in {"partially_satisfied","blocked"}
                                                and data.get("reason")=="checkpoint_saved")
                self.line("Objective",OBJECTIVE_STATUS[status])
                read_results=data.get("read_results")
                if isinstance(read_results,list) and read_results:
                    self.show(json.dumps(read_results,indent=2,ensure_ascii=True))
        elif name=="objective_progress":
            phase=data.get("phase")
            if phase=="action_dispatched":
                self.line("Objective","Broker action dispatched")
            elif phase=="effect_independently_verified":
                self.line("Objective","Effect independently verified")
        elif name=="effects_covered_by_instruction":
            self.line("Objective","Covered by your instruction: "+"; ".join(several(data,"acts"))[:200])
        elif name=="condition_rechecked":
            self.line("Objective","Condition still holds" if data.get("holds") else "Condition no longer holds")
        elif name=="effect_already_present":
            self.line("Workspace",f'Already in place: {text("path")}')
        elif name in {"browser_press_observed","native_press_observed"}:
            self.line("Browser" if name.startswith("browser") else "Windows",f'Pressed {text("label")}')
        elif name=="objective_requirement_unfinished":
            self.line("Objective",f'Not done: {text("remaining")}')
        elif name=="live_frame_skipped":
            self.voice.screen_status.set("No new approved frame to send")
        elif name=="operator_windows":
            windows=data.get("windows")
            self.window_choices=[window for window in windows if isinstance(window,dict)] if isinstance(windows,list) else []
        elif name=="browser_ordered_outcome_review":
            self.ordered_review=True
            self.line("Browser",f'{count(data,"verified_steps")} verified actions · Review the task outcome')
        elif name=="public_research_paused":
            self.research_paused=True
            self.line("Browser","Read-only research checkpoint saved before output")
        elif name=="public_research_review":
            self.research_review=data.get("decision")
            if self.research_review=="insufficient":
                self.line("Browser","Sources observed. The requested outcome still lacks evidence.")
            elif self.research_review=="unsupported":
                self.line("Browser","Research objective needs an unsupported operation.")
        elif name=="planning_provider_response":
            self.planning_provider_error=data.get("http_status")
            self.line("Model",f'Provider returned HTTP {self.planning_provider_error}')
        elif name in {"browser_objective_verified","native_objective_verified","public_research_verified"}:
            self.line("Windows" if name.startswith("native") else "Browser",
                      "Route evidence recorded" if data.get("verified") is True else "Route evidence incomplete")
            if data.get("reads"):
                excerpts=json.dumps(data["reads"],indent=2,ensure_ascii=True)
                self.show(text("answer")+"\n\n"+excerpts if data.get("answer") else excerpts)
            if data.get("learned"):
                self.line("Workflow","Saved a verified reusable recipe")
        elif name=="objective_output_verified":
            self.checks+=1
            self.line("Workspace",f'Verified new file {text("path")}')
        elif name=="objective_skill_storage_failed":
            self.line("Workflow","The verified recipe could not be saved")
        elif name in {"browser_objective_step_checked","native_objective_step_checked"}:
            self.checks+=1
            self.line("Browser" if name.startswith("browser") else "Windows",f'{count(data,"requirements_checked")} outcome requirements checked')
        elif name in {"browser_objective_stopped","native_objective_stopped"}:
            self.ordered_stop_reason=data.get("reason")
            self.ordered_stopped=count(data,"verified_actions")
            self.line("Browser" if name.startswith("browser") else "Windows",
                      f'Stopped after {self.ordered_stopped} verified actions')
        elif name=="browser_ordered_task_stopped":
            self.ordered_stopped=count(data,"verified_steps")
            self.line("Browser",f'Stopped after {self.ordered_stopped} verified actions')
        elif name=="skill_library":
            self.skills.delete(*self.skills.get_children())
            self.recipes={}
            for item in data.get("recipes") or []:
                try:
                    key,recipe=item["key"],item["descriptor"]
                    recipe["route"],recipe["operations"],recipe["slots"]
                except (KeyError,TypeError):
                    self.line("Runtime","A saved recipe could not be read")
                    continue
                self.recipes[key]=recipe
                self.skills.insert("","end",iid=key,values=(recipe["route"],", ".join(recipe["operations"]),", ".join(recipe["slots"])))
            self.tabs.select(2)
        elif name=="skill_deleted":
            key=text("key")
            if self.skills.exists(key):
                self.skills.delete(key)
            self.recipes.pop(key,None)
            self.tabs.select(2)
        elif name=="planning_model_response":
            self.calls+=count(data,"calls")
            self.bytes+=count(data,"request_body_bytes")+count(data,"response_body_bytes")
            # Some services report only the two parts.
            whole=data.get("total_tokens") is not None
            self.tokens+=count(data,"total_tokens") if whole else count(data,"input_tokens")+count(data,"output_tokens")
            self.usage_reports+=int(whole or data.get("input_tokens") is not None)
            cost=data.get("cost")
            estimate=data.get("estimated_cost_microusd")
            if data.get("escalated"):
                estimate_text=f"${estimate/1_000_000:.6f} estimated" if estimate is not None else "estimate unavailable"
                self.line("Model",f'Reasoning escalation · {count(data,"elapsed_us")/1000:.0f} ms · {estimate_text}')
            else:
                self.line("Model",f'{count(data,"elapsed_us")/1000:.0f} ms · Cost {cost if cost is not None else "unavailable"}')
        elif name=="visual_workflow_review":
            self.calls+=count(data,"model_calls")
            self.line("Visual","Fresh frame proposal")
        elif name=="route_selected":
            self.line(text("route").title(),"Selected scope")
        elif name in {"verified_step","graph_node_verified","workflow_stage_verified","visual_workflow_verified","browser_ordered_step_verified"}:
            self.checks+=1
            self.line("Workflow",name.replace("_"," "))
        elif name in {"graph_node_started","graph_node_skipped","graph_stopped","workflow_stage_start","workflow_stopped"}:
            self.line("Workflow",f'{name.replace("_"," ")} · {data.get("node",data.get("stage",""))}')
        elif data.get("route")=="browser" and data.get("ok"):
            seen=data.get("observation")
            self.line("Browser",f'{seen.get("type","action") if isinstance(seen,dict) else "action"} · {count(data,"broker_us")/1000:.1f} ms')
        elif "primary" in data and not self.workflow:
            self.show(json.dumps(data,indent=2,ensure_ascii=True))
        if name in LEGACY_TERMINAL_EVENTS and not self.objective_protocol and self.objective_status is None:
            flags=[data[key] for key in ("objective_verified","task_completed","goal_verified","task_outcome_verified","verified")
                   if key in data]
            self.final_verified=bool(flags) and all(flag is True for flag in flags)
        usage=f"{self.tokens} reported tokens" if self.usage_reports else "Token data unavailable"
        self.meter.set(f"{self.checks} verification events   ·   {self.calls} metered calls   ·   {usage}   ·   {self.bytes} reported body bytes")

    def live_event(self,name,data):
        # Any field may be missing. What is not there is never taken for good news.
        text=lambda key:str(data.get(key) or "")
        if name in {"live_finished","live_stopped","live_ready","live_idle"}:
            self.halting,self.way=None,[]
        if name=="live_question_closed":
            # New words or a stop withdrew it. An answer would come too late.
            self.closed_question=max(self.closed_question,count(data,"id"))
            if self.pending and self.pending["id"]<=self.closed_question:
                self.pending=None
                self.buttons()
                self.show("")
        elif name=="live_doing":
            self.working=True
            if not self.halting:
                self.bar.tell("Working",on_the_way(short_step(text("step")),self.way))
        elif name=="live_route":
            self.way=data.get("steps") if isinstance(data.get("steps"),list) else []
            self.line("Live",("Route: "+" › ".join(plain_name(str(part),40) for part in self.way))[:300])
        elif name=="live_wrong_turn":
            self.line("Live",f'Something else came up after {text("step")}. Trying another way.'[:200])
        elif name=="live_withheld":
            self.line("Live","Nothing was sent, as a name on the screen must stay here.")
        elif name=="live_app_allowed":
            self.line("Live",f'Using {plain_name(text("name"))}, which you always allow')
        elif name=="live_step":
            seen=data.get("seen") is True
            self.checks+=int(seen)
            if not self.halting:
                self.bar.tell("Thinking","")
            self.line("Live",(text("step") if seen else f'Nothing visible changed: {text("step")}')[:200])
        elif name=="live_step_refused":
            self.line("Live",f'Not done: {text("reason")}'[:200])
        elif name=="live_model_call":
            if data.get("outcome")=="http_error":
                self.line("Model",f'Provider returned HTTP {text("http_status")}'+(" · too many requests for this key" if data.get("http_status")==429 else ""))
        elif name=="live_opened":
            self.line("Live",f'Opened {plain_name(text("name"))}'[:200])
        elif name=="live_corrected":
            self.line("Live","Changed course")
        elif name=="live_stopped":
            halted,self.halted=self.halted,False
            self.attention=not halted
            self.finished_text="Stopped." if halted else f'Could not finish: {text("reason")}'
            self.line("Live",self.finished_text[:300])
            self.voice.announce("Stopped." if halted else "That could not be finished.")
        elif name=="live_finished":
            # Shown if the rest of this cannot be read.
            self.finished_text,self.attention="Please check. The result could not be shown.",True
            halted,self.halted=self.halted,False
            word,notes,say=read_result(data,halted)
            steps=count(data,"steps")
            self.finished_text=" ".join(filter(None,(word,notes,say)))
            self.attention=bool(notes) or word=="Please check."
            # Only what was checked is called done.
            answered=say if data.get("answered") is True else ""
            self.voice.announce(word if halted else f"Something needs checking. {answered}" if self.attention else answered or
                                ("I did what I could. Please check it." if word=="Not verified." else word if word in {"Done.","Undone."} else say or word))
            self.line("Live",f'{steps:g} steps in {count(data,"elapsed_ms")/1000:.1f}s'+(f" · Please check. {notes or say}"[:200] if self.attention else ""))
            if count(data,"estimated_cost_usd"):
                self.live_cost=(self.live_cost or 0)+count(data,"estimated_cost_usd")
                self.line("Live",f'About ${self.live_cost:.4f} for the model so far, voice not included')
            note=data.get("model_note")
            self.show(" ".join(filter(None,(word,notes)))+"\n\n"+text("say")+(f"\n\nNot verified: {note}" if note else ""))
        elif name=="live_idle":
            # The no came after everything was done.
            self.halted=False
            self.status.set("Nothing is under way. Live is on.")
            self.bar.tell("Ready",self.finished_text,result=True,attention=self.attention)
        elif name=="live_ready":
            # Words that were sent while this was on its way are still to come.
            self.working=self.working and time.monotonic()-self.said_at<.15
            self.halted=False
            self.status.set("Live is on. Type or say what to do.")
            self.bar.tell("Ready",self.finished_text,result=True,attention=self.attention)

    def render_history(self):
        self.history_table.delete(*self.history_table.get_children())
        for row in reversed(self.history):
            if isinstance(row,dict):
                self.history_table.insert("","end",values=(row.get("utc"),row.get("result"),row.get("checks"),f'{row.get("ms",0)} ms'))

    def clear_history(self):
        if messagebox.askyesno("Clear history","Remove OpenDive's local execution summaries?",parent=self.root):
            try:
                (self.data/"history.json").unlink(missing_ok=True)
                self.history=[]
                self.render_history()
            except OSError as error:
                self.status.set(str(error))

    def finish(self,code):
        """The engine ended. Whatever fails here, a new one can start and the window can be closed."""
        process,stopper=self.process,self.stop_event
        self.process=self.stop_event=self.pending=self.live_frame=self.halting=None
        live,self.live_session=self.live_session,False
        self.working=False
        try:
            process.stdin.close()
        except OSError:
            # Something was still on its way to it.
            pass
        try:
            stopper.close()
            self.finished(code,live)
        except Exception as error:
            for button in (self.cancel_button,self.pause_button):
                button.configure(state="disabled")
            self.run_button.configure(state="normal",text="Run task")
            self.broken("end",error)
        finally:
            if self.closing:
                self.root.destroy()

    def finished(self,code,live):
        self.restore_review_window()
        self.run_button.configure(text="Run task")
        self.buttons()
        if live:
            self.bar.ask(None)
            self.bar.tell("Stopped" if self.stopping else "Off","" if self.stopping else "say or type to start again")
            if not self.live.get():
                self.put_away()
        for button in (self.cancel_button,self.pause_button):
            button.configure(state="disabled")
        self.run_button.configure(state="normal")
        state="Stopped" if self.stopping else "Process failed" if code else "Verification recorded" if self.final_verified else "Finished"
        if not code and self.research_paused and not self.stopping:
            state="Research paused before output"
        if code and self.ordered_stopped is not None and not self.stopping:
            state=("Objective planning budget is zero" if self.ordered_stop_reason=="planning_budget_zero"
                   else f"Stopped after {self.ordered_stopped} verified actions")
        if code and self.research_review in {"insufficient","unsupported"} and not self.stopping:
            state="Research incomplete. No delivery verified."
        if code and self.planning_provider_error==429 and not self.stopping:
            state="Planning quota or rate limit reached"
        if not code and self.ordered_review and not self.stopping:
            state="Actions verified. Review the task outcome."
        if code or self.stopping:
            self.final_verified=False
            self.objective_verified_at=None
        if self.objective_status=="effect_uncertain":
            state=OBJECTIVE_STATUS["effect_uncertain"]
        elif not self.stopping and not (code and self.planning_provider_error==429):
            if not code and self.objective_checkpoint_saved:
                state="Research paused before output" if self.research_paused else "Workflow paused at checkpoint"
            elif self.objective_status and (not code or self.objective_status!="fully_verified"):
                state=OBJECTIVE_STATUS[self.objective_status]
            elif self.objective_protocol and not code and not self.research_paused:
                state="Objective result unavailable"
        if live and not self.stopping:
            state="Live ended"
        self.status.set(state)
        if not code and self.window_choices is not None and not self.closing and not self.stopping:
            self.root.after_idle(self.select_window,self.window_choices)
        self.window_choices=None
        if self.final_verified and not self.stopping and not code:
            finished=self.objective_verified_at if self.objective_verified_at is not None else time.monotonic()
            span={"submission_to_verified_ms":round((finished-self.started)*1000,3)}
            if self.instruction_started is not None:
                span["first_audio_submission_to_verified_ms"]=round((finished-self.instruction_started)*1000,3)
            self.last_verified_timing=span
            label="Voice submission to verification" if self.instruction_started is not None else "Task submission to verification"
            self.line("Runtime",f"{label} · {list(span.values())[-1]:.1f} ms")
            if not self.closing:
                self.voice.progress()
        self.line("Runtime",f"Process exit {code}")
        if self.workflow and self.retain.get():
            self.history.append({"utc":datetime.now(timezone.utc).isoformat(timespec="seconds"),
                "result":state,"checks":self.checks,"ms":round(1000*(time.monotonic()-self.started)),"metered_calls":self.calls,
                **(self.last_verified_timing or {})})
            self.history=self.history[-200:]
            try:
                save(self.data/"history.json",self.history)
                self.render_history()
            except OSError:
                self.status.set("Local history could not be saved")

    def broken(self,where,error):
        """Something could not be shown. That is said, and what comes after it still counts."""
        text=f"OpenDive could not show something ({plain_name(where)}: {type(error).__name__} {plain_name(error,120)}). Please check the window you work in."
        for tell in (lambda:self.line("Runtime",text),lambda:self.status.set(text),lambda:self.bar.tell(self.bar.state,text,attention=True)):
            try:
                tell()
            except Exception:
                # The place to say it is broken too. The others remain.
                pass

    def poll(self):
        """Look for what the engine said. This goes on until it has ended, whatever one event does."""
        try:
            for _ in range(96):
                try:
                    kind,data=self.events.get_nowait()
                except queue.Empty:
                    break
                try:
                    self.take(kind,data)
                except Exception as error:
                    self.broken(data.get("event") or kind if isinstance(data,dict) else kind,error)
                    if kind=="approval":
                        # A question that cannot be shown cannot be answered.
                        self.cancel(True)
                if kind=="exit":
                    break
        finally:
            if self.process is not None:
                self.root.after(35,self.poll)

    def take(self,kind,data):
        if kind=="exit":
            self.finish(data)
        elif kind=="fault":
            self.cancel(True)
        elif self.stopping:
            return
        elif kind=="live_frame":
            if self.live_frame and self.upload.get():
                self.voice.accept_frame(self.live_frame, *data)
        elif kind=="approval":
            self.review_asked(data)
        elif kind=="diagnostic":
            if self.diagnostics.get():
                self.line("Diagnostics",ascii(data)[:390])
        else:
            self.event(data)

    def review_asked(self,data):
        # New words withdraw a review, so a later one may replace it.
        replaced=self.live_session and self.pending and type(data.get("id")) is int and data["id"]>self.pending["id"]
        if (self.pending and not replaced or type(data.get("id")) is not int or not isinstance(data.get("prompt"),str)
            or not re.fullmatch(r"[0-9a-f]{64}", str(data.get("review","")))):
            self.cancel(True)
            return
        if self.live_session and data["id"]<=self.closed_question:
            return
        self.restore_review_window()
        if self.live_frame and not self.paused:
            decision = self.voice.screen_review(self.live_frame, data)
            if decision is not None:
                self.pending=data
                self.reply(decision)
                return
        try:
            self.show(data["prompt"] + ("\n\nAfter approving, return to the selected window within 3 seconds."
                                       if self.needs_foreground(data) else ""),data.get("image_review"))
        except (KeyError,TypeError,ValueError,tk.TclError):
            self.cancel(True)
            return
        self.pending=data
        self.tabs.select(0)
        self.status.set("Paused at consent" if self.paused else "Review required")
        self.buttons()
        self.asked_at=time.monotonic()
        if self.live_session:
            question=read_question(data["prompt"],data.get("lasting"))
            # All of it is said, or none. A yes to a part would cover more than was heard.
            self.voice.announce(question.text if question.whole and len(question.text)<=230 else "Please read the question on the screen before you answer.")


def main():
    parser=argparse.ArgumentParser()
    parser.add_argument("binary",type=Path)
    parser.add_argument("--live",action="store_true",help="open the small Live bar, with this window minimised")
    args=parser.parse_args()
    if sys.platform!="win32":
        raise SystemExit("Windows required")
    if args.live:
        once=OpenOnce(Path(os.environ["LOCALAPPDATA"])/"OpenDive")
        if not once.first:
            once.ask_first()
            print("OpenDive Live is already open.")
            return
    root=tk.Tk()
    if args.live:
        root.withdraw()
    app=Workbench(root,args.binary.resolve(strict=True))
    if args.live:
        app.once=once
        app.open_live()
    root.mainloop()


if __name__=="__main__":
    main()
