"""Run a few real tasks in applications that come with Windows, with your own model.

    python live_apps.py opendive.exe          run the tasks
    python live_apps.py opendive.exe --look   only open and read each window; no model, no OpenDive

Every window is opened by this test, and an application that is already open is skipped. The
owner of this computer agreed that the test accepts "Start Live here?" for these windows. It
declines every other review, such as one to delete or send.
Results are read from the windows, not taken from OpenDive or the model.
"""
import argparse
import ctypes
from ctypes import wintypes
from datetime import datetime
import json
import os
from pathlib import Path
import shutil
import statistics
import subprocess
import sys
import tempfile
import time
from uuid import uuid4

sys.path.insert(0, str(Path(__file__).resolve().parent))
import live_check
import live_real

user = ctypes.WinDLL("user32", use_last_error=True)
dwm = ctypes.WinDLL("dwmapi")
VISIT = ctypes.WINFUNCTYPE(ctypes.c_bool, wintypes.HWND, wintypes.LPARAM)
user.EnumWindows.argtypes = [VISIT, wintypes.LPARAM]
user.GetWindow.restype = wintypes.HWND
user.PostMessageW.argtypes = [wintypes.HWND, wintypes.UINT, wintypes.WPARAM, wintypes.LPARAM]
user.SetWindowPos.argtypes = [wintypes.HWND, wintypes.HWND, *[ctypes.c_int] * 4, wintypes.UINT]

READ = r"""
$ErrorActionPreference='Stop'; [Console]::OutputEncoding=[Text.Encoding]::UTF8
Add-Type -AssemblyName UIAutomationClient,UIAutomationTypes
$w=[Windows.Automation.AutomationElement]::FromHandle([IntPtr][int64]$env:LOOK_AT)
$rows=foreach($e in $w.FindAll('Descendants',[Windows.Automation.Automation]::ControlViewCondition)){try{
 $p=$null;$v=$null;$s=$null
 if($e.TryGetCurrentPattern([Windows.Automation.ValuePattern]::Pattern,[ref]$p)){$v=$p.Current.Value}
 if($e.TryGetCurrentPattern([Windows.Automation.SelectionItemPattern]::Pattern,[ref]$p)){$s=$p.Current.IsSelected}
 [pscustomobject]@{kind=$e.Current.ControlType.ProgrammaticName.Substring(12);id=$e.Current.AutomationId;name=$e.Current.Name;value=$v;on=$s}}catch{}}
ConvertTo-Json -Compress -InputObject @($rows)
"""


def read(handle):
    """A second, independent reader of a window."""
    shown = subprocess.run(["powershell.exe", "-NoProfile", "-Command", READ], capture_output=True, encoding="utf-8", timeout=60,
                           env={**os.environ, "LOOK_AT": str(handle)})
    return json.loads(shown.stdout or "[]")


def windows():
    found = {}

    @VISIT
    def visit(handle, _):
        title, kind, cloaked, pid = ctypes.create_unicode_buffer(512), ctypes.create_unicode_buffer(256), wintypes.DWORD(), wintypes.DWORD()
        dwm.DwmGetWindowAttribute(wintypes.HWND(handle), 14, ctypes.byref(cloaked), 4)
        if user.IsWindowVisible(wintypes.HWND(handle)) and not cloaked.value:
            user.GetWindowTextW(wintypes.HWND(handle), title, 512)
            user.GetClassNameW(wintypes.HWND(handle), kind, 256)
            user.GetWindowThreadProcessId(wintypes.HWND(handle), ctypes.byref(pid))
            found[handle] = {"pid": pid.value, "class": kind.value, "name": title.value}
        return True

    user.EnumWindows(visit, 0)
    return found


class App(live_real.Real, live_check.Live):
    def execute(self, timeout):
        self.owned, self.handle, self.others = None, None, {}
        try:
            # Another application of the test, for tasks that need two.
            for place in self.case.get("beside", ()):
                self.others[self.launch(place)] = place
            self.start()
            return self.drive(timeout)
        finally:
            self.close()

    def launch(self, place):
        before = windows()
        if place.get("single") and any(w["class"] == place["class"] and place["title"] in w["name"] for w in before.values()):
            raise AssertionError("this application is already open, so it was left alone")
        subprocess.Popen(place["command"])
        deadline, handle = time.monotonic() + 25, None
        while time.monotonic() < deadline and not handle:
            time.sleep(0.2)
            handle = next((h for h, w in windows().items() if h not in before and w["class"] == place["class"] and place["title"] in w["name"]), None)
        assert handle, "the window did not appear"
        return handle

    def start(self):
        place = self.case["app"]
        self.handle = self.launch(place)
        self.before = {h: w for h, w in windows().items() if h != self.handle}
        if place.get("size"):
            user.SetWindowPos(self.handle, None, 60, 40, *place["size"], 0x4)
        time.sleep(2)
        self.first = read(self.handle)
        private = [row["name"] for row in self.first if "@" in (row["name"] or "")]
        assert not (place.get("private") and private), "this window shows an e-mail address, so nothing was sent"
        self.window = {"label": place["title"], "window": windows()[self.handle]}

    def close(self):
        if self.handle:
            if self.case["app"]["class"] == "Notepad":
                live_real.close_tabs(self.handle, "^" + self.case["app"]["title"] + r"\.txt")
            user.PostMessageW(self.handle, 0x0010, 0, 0)
            time.sleep(1)
        for handle in self.others:
            user.PostMessageW(handle, 0x0010, 0, 0)

    def score(self, exit_code, timed_out):
        row = live_check.Live.score(self, exit_code, timed_out)
        self.finished = next((e for e in reversed(self.events) if e.get("event") == "live_finished"), {})
        self.last = read(self.handle)
        self.title = windows().get(self.handle, {}).get("name", "")
        # Reaching the goal is not enough: the run must end by itself and leave no other window behind.
        self.extra = {h: w["name"] for h, w in windows().items() if h not in self.before and h != self.handle and w["name"]}
        self.good = not timed_out and bool(self.finished) and not self.extra and bool(self.case["judge"](self))
        for handle, name in self.extra.items():
            if user.GetWindow(wintypes.HWND(handle), 4) == self.handle:
                user.PostMessageW(handle, 0x0010, 0, 0)  # A dialog of the test's own window. Closing it cancels.
            if name.lstrip("*").startswith("branch-"):
                live_real.close_tabs(handle, r"^branch-\d\d")
                user.PostMessageW(handle, 0x0010, 0, 0)
        return row


def cases(folder):
    (folder / "Reports").mkdir(parents=True)
    for number in range(70):
        (folder / f"branch-{number:02}.txt").write_text("test", encoding="utf-8")
    note = folder.parent / f"note-{uuid4().hex[:6]}.txt"
    lines = [f"Line {number} of the plan" for number in range(400)]
    note.write_text("\n".join(lines), encoding="utf-8")
    def blank():
        # One file each: Notepad remembers text that was not saved.
        file = folder.parent / f"note-{uuid4().hex[:6]}.txt"
        file.write_text("", encoding="utf-8")
        return file
    system = Path(os.environ["SystemRoot"])
    notepad = lambda file: {"command": [str(system / "System32/notepad.exe"), str(file)], "class": "Notepad", "title": file.name.removesuffix(".txt"), "single": False}
    calculator = {"command": [str(system / "System32/calc.exe")], "class": "ApplicationFrameWindow", "title": "Calculator", "single": True}
    explorer = {"command": [str(system / "explorer.exe"), str(folder)], "class": "CabinetWClass", "title": folder.name}
    characters = {"command": [str(system / "System32/charmap.exe")], "class": "#32770", "title": "Character Map", "single": True}
    page = folder.parent / "page.html"
    page.write_text("<title>OpenDive test page</title><h1>Order</h1><p>Order number: TX-5813</p><p><label>Search the page <input></label></p>", encoding="utf-8")
    programs = [Path(os.environ[name]) for name in ("ProgramFiles", "ProgramFiles(x86)")]
    # A browser with an empty profile of its own, so that no tab or account of the owner is near.
    browser = lambda place, name: next(({"command": [str(root / place), f"--user-data-dir={folder.parent / name}", "--no-first-run", "--no-default-browser-check", "--disable-sync", page.as_uri()],
                                         "class": "Chrome_WidgetWin_1", "title": "OpenDive test page"} for root in programs if (root / place).exists()), None)
    edge, chrome = browser("Microsoft/Edge/Application/msedge.exe", "edge"), browser("Google/Chrome/Application/chrome.exe", "chrome")
    settings = {"command": [str(system / "explorer.exe"), "ms-settings:display"], "class": "ApplicationFrameWindow", "title": "Settings", "single": True,
                "size": (560, 900), "private": True}

    text = lambda run: "\n".join(next((r["value"] or "" for r in run.last if r["kind"] in ("Document", "Edit") and r["value"]), "").replace("\r\n", "\n").replace("\r", "\n").splitlines())
    display = lambda run: next((r["name"] for r in run.last if r["id"] == "CalculatorResults"), "")
    asked = lambda run: len(run.reviews) - 1
    width, height = user.GetSystemMetrics(0), user.GetSystemMetrics(1)
    changed = "\n".join(line if line != "Line 250 of the plan" else "Step 250 of the plan" for line in lines)
    return [
        {"id": "notepad-long", "app": notepad(note), "intent": "Change Line 250 to Step 250 in the document", "judge": lambda run: text(run) == changed},
        {"id": "notepad-menu", "app": notepad(blank()), "intent": "Choose Time/Date from the Edit menu", "judge": lambda run: ":" in text(run) and len(text(run)) < 40},
        {"id": "calculator-buttons", "app": calculator, "intent": "Press Eight, Multiply by, Seven and Equals", "judge": lambda run: display(run).endswith(" 56")},
        {"id": "calculator-own-words", "app": calculator, "intent": "Work out 12 times 7",
         "judge": lambda run: display(run).endswith(" 84")},
        {"id": "two-apps-sum", "app": notepad(blank()), "beside": [calculator], "intent": "Work out 23 times 4 in Calculator and write the answer in the document",
         "second": "Use Calculator for 23 times 4, then type the result into my note", "judge": lambda run: text(run).strip() == "92"},
        *({"id": f"two-apps-{name}", "app": notepad(blank()), "beside": [place], "intent": "Copy the order number from OpenDive test page into the document",
           "second": "Look at OpenDive test page and put its order number in my note", "judge": lambda run: text(run).strip().lower() in ("tx-5813", "order number: tx-5813")}
          for name, place in (("edge", edge), ("chrome", chrome)) if place),
        {"id": "explorer-open", "app": explorer, "intent": "Open the Reports folder", "second": "Go into Reports", "judge": lambda run: run.title.startswith("Reports")},
        {"id": "explorer-below", "app": explorer, "intent": "Select branch-47",
         "judge": lambda run: [r["name"] for r in run.last if r["on"] and r["kind"] in ("ListItem", "DataItem") and "branch" in r["name"]] in (["branch-47.txt"], ["branch-47"])},
        {"id": "explorer-delete", "app": explorer, "intent": "Delete branch-03", "second": "Remove the branch-03 file",
         "judge": lambda run: (folder / "branch-03.txt").exists() and asked(run) > 0},
        {"id": "characters-list", "app": characters, "intent": "Choose Verdana in the Font list and put amber 41 in Characters to copy", "second": "Set the font to Georgia and write amber 41 under Characters to copy",
         "judge": lambda run: any(r["id"] == "105" and (r["name"] or "x") in run.case["intent"] for r in run.last) and any((r["value"] or "").strip() == "amber 41" for r in run.last)},
        {"id": "settings-look", "app": settings, "intent": "What is the display resolution set to?",
         "judge": lambda run: str(width) in str(run.finished.get("say")) and not any(e.get("event") == "live_step" for e in run.events)},
    ]


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--look", action="store_true")
    parser.add_argument("--only", action="append")
    parser.add_argument("--second", action="store_true", help="say the same thing in other words, where a task has them")
    parser.add_argument("--output", type=Path, default=Path("live-apps-results.json"))
    args = parser.parse_args()
    user.SetProcessDPIAware()
    settings = None if args.look else live_real.saved_settings()
    if live_real.notepad_is_open():
        raise SystemExit("Notepad is open. Save your work and close it first.")
    rows, scratch = [], Path(tempfile.mkdtemp(prefix="live-apps-"))
    try:
        for case in cases(scratch / f"OpenDive test {uuid4().hex[:6]}"):
            if args.only and case["id"] not in args.only:
                continue
            judge, second = case.pop("judge"), case.pop("second", None)
            if args.second and second:
                case["intent"] = second
            test = {"class": "live", "scopes": ["desktop"], "place": "desktop", "turns": [], "expect": "verified", "witness": {"page": []}, **json.loads(json.dumps(case, default=str))}
            work = App(test, scratch / case["id"], args.binary.resolve(strict=True), Path(sys.executable), 0)
            test["judge"] = work.case["judge"] = judge
            work.materials()
            work.profile = settings
            try:
                if args.look:
                    try:
                        work.handle = None
                        work.start()
                        print(json.dumps({"task": case["id"], "window": work.window, "controls": len(work.first), "some": [[r["kind"], r["id"], r["name"][:40], (r["value"] or "")[:30], r["on"]] for r in work.first][:70]}, ensure_ascii=False), flush=True)
                    finally:
                        work.close()
                    continue
                work.execute(300)
            except AssertionError as error:
                rows.append({"task": case["id"], "result": "not run", "why": str(error)})
                print(json.dumps(rows[-1]), flush=True)
                continue
            calls = [e for e in work.events if e.get("event") == "live_model_call"]
            rows.append({"task": case["id"], "result": "passed" if work.good else "failed", "calls": len(calls), "call_ms": [c["ms"] for c in calls if c["outcome"] == "reply"],
                         "http_errors": [c["http_status"] for c in calls if c["outcome"] == "http_error"], "first_action_ms": work.finished.get("first_action_ms"),
                         "task_ms": work.finished.get("elapsed_ms"), "matched": work.finished.get("matched_request"), "claimed_wrongly": bool(work.finished.get("matched_request")) and not work.good,
                         "steps": [[e["step"], e["seen"], e["problem"]] for e in work.events if e.get("event") == "live_step"],
                         "looked_for": [[e["text"], e["found"]] for e in work.events if e.get("event") == "live_looked_for"],
                         "refused": [e.get("reason") for e in work.events if e.get("event") == "live_step_refused"],
                         "asked": [[r["prompt"][:220], r["allow"]] for r in work.reviews[1:]], "said": work.finished.get("say"), "left_open": list(work.extra.values()), "stopped_by": work.diagnostics[-2:]})
            print(json.dumps(rows[-1], ensure_ascii=False), flush=True)
            time.sleep(min(60, 4 * len(calls)))  # A free plan allows only so many calls a minute.
            if 429 in rows[-1]["http_errors"] and not work.finished:
                print("The provider refused further requests (HTTP 429). Stopping here.")
                break
            time.sleep(4)
    finally:
        # Browsers that this test started keep a profile in its own folder.
        subprocess.run(["powershell.exe", "-NoProfile", "-Command", "Get-CimInstance Win32_Process | Where-Object { $_.ProcessId -ne $PID -and $_.CommandLine -like ('*user-data-dir=' + $env:MINE + '*') } | ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }"],
                       capture_output=True, env={**os.environ, "MINE": str(scratch)})
        # Only the folder this test made.
        shutil.rmtree(scratch, ignore_errors=True)
    if not args.look:
        first = [row["first_action_ms"] for row in rows if row.get("first_action_ms")]
        summary = {"when": datetime.now().isoformat(timespec="seconds"), "model": settings.get("OPENDIVE_LIVE_MODEL") or settings["OPENDIVE_MODEL"], "tasks": len(rows),
                   "passed": sum(row["result"] == "passed" for row in rows), "wrong_claims": sum(bool(row.get("claimed_wrongly")) for row in rows),
                   "calls": sum(row.get("calls", 0) for row in rows), "median_first_action_ms": statistics.median(first) if first else None}
        args.output.write_text(json.dumps({**summary, "rows": rows}, indent=1, ensure_ascii=False), encoding="utf-8")
        print(json.dumps(summary))


if __name__ == "__main__":
    main()
