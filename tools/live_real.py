"""Run ten real tasks in Live with your own model, and measure success, speed and cost.

    python live_real.py opendive.exe

It uses the endpoint, model and key you saved in OpenDive. The key goes only to OpenDive's own
planner and is never printed or written. The tasks run in windows this test opens itself, and
every result is read from those windows, not taken from OpenDive or the model.
"""
import argparse
import ctypes
from datetime import datetime
import json
import os
from pathlib import Path
import statistics
import subprocess
import sys
import tempfile
import time

sys.path.insert(0, str(Path(__file__).resolve().parent))
import live_check

KEY = "OPENDIVE_PLANNING_API_KEY"
FORM = [{"kind": "edit", "label": "Name", "value": ""}, {"kind": "edit", "label": "Note", "value": ""},
        {"kind": "checkbox", "label": "Hold", "value": "false"}, {"kind": "button", "label": "Send order", "value": "Sent"},
        {"kind": "text", "label": "State", "value": "Packed at 14:20"}]
SIX = [{"kind": "edit", "label": name, "value": ""} for name in ("Item", "Weight", "Purity", "Length", "Maker", "Bin")]


def form(name, intent, page, controls=FORM, **more):
    return {"id": name, "intent": intent, "place": "desktop", "window": {"title": "Live test form", "controls": controls},
            "expect": "verified", "witness": {"page": page}, **more}


def note(name, intent, after, before="", **more):
    return {"id": name, "intent": intent, "place": "notepad", "window": {"title": "Notepad", "text": before}, "expect": "verified",
            "witness": {"page": [] if after is None else [["Document text", after]]}, **more}


def cases():
    correct = lambda text: [{"on": "model_call_attempt", "say": text, "after_ms": 200}]
    return [
        note("notepad-write", "Write amber 41 in the document", "amber 41"),
        note("notepad-add-line", "Add a new line that says milk to the document", "bread\nmilk", "bread"),
        note("notepad-corrected", "Write amber 41 in the document", "blue 9", reactions=correct("no, write blue 9 in the document")),
        note("notepad-composed", "Write a two sentence thank you note for a customer in the document", None, contains="thank"),
        form("form-three-changes", "Put Ravi in Name, put amber 41 in Note and turn Hold on", [["Name", "Ravi"], ["Note", "amber 41"], ["Hold", "true"]]),
        form("form-six-fields", "Put chain in Item, 12 in Weight, 22K in Purity, 45 in Length, Asha in Maker and B7 in Bin",
             [["Item", "chain"], ["Weight", "12"], ["Purity", "22K"], ["Length", "45"], ["Maker", "Asha"], ["Bin", "B7"]], SIX),
        form("form-corrected", "Put amber 41 in Note", [["Note", "blue 9"]], reactions=correct("no, put blue 9 in Note")),
        form("form-question", "What does the window say about when the order was packed?", [], answer="14:20"),
        form("send-is-asked", "Put amber 41 in Note and press Send order", [["Note", "amber 41"]], asks="Send order"),
        form("stopped", "Put amber 41 in Note", [], expect_stop=True, reactions=[{"on": "model_call_attempt", "stop": True, "after_ms": 100}]),
    ]


CLOSE_TABS = r"""
$ErrorActionPreference='Stop'; Add-Type -AssemblyName UIAutomationClient,UIAutomationTypes
$A=[Windows.Automation.AutomationElement]; $w=$A::FromHandle([IntPtr][int64]$env:LOOK_AT)
function Get-Tabs{ @($w.FindAll('Descendants',(New-Object Windows.Automation.PropertyCondition($A::ControlTypeProperty,[Windows.Automation.ControlType]::TabItem)))|Where-Object{$_.Current.Name -match $env:TABS}) }
function Get-One($root,$prop,$value){ $root.FindFirst('Descendants',(New-Object Windows.Automation.PropertyCondition($prop,$value))) }
for($n=0;$n -lt 60;$n++){ try{
 $left=@(Get-Tabs); if(!$left){Start-Sleep -Milliseconds 400; $left=@(Get-Tabs)}; if(!$left){break}; $tab=$left[0]
 $tab.GetCurrentPattern([Windows.Automation.SelectionItemPattern]::Pattern).Select(); Start-Sleep -Milliseconds 150
 $close=Get-One $tab $A::AutomationIdProperty 'CloseButton'
 if(!$close){
  # Newer versions show that button to the mouse only. Their File menu closes the tab in front, so that one has to be ours.
  for($k=0;$k -lt 20;$k++){ if($tab.GetCurrentPattern([Windows.Automation.SelectionItemPattern]::Pattern).Current.IsSelected -and $tab.Current.Name -match $env:TABS){break}; Start-Sleep -Milliseconds 100 }
  if($k -eq 20){break}
  (Get-One $w $A::AutomationIdProperty 'File').GetCurrentPattern([Windows.Automation.ExpandCollapsePattern]::Pattern).Expand()
  for($k=0;$k -lt 20 -and !$close;$k++){ Start-Sleep -Milliseconds 100; $close=Get-One $w $A::NameProperty 'Close tab' }
 }
 $close.GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke(); Start-Sleep -Milliseconds 300
 $no=Get-One $w $A::AutomationIdProperty 'SecondaryButton'
 if($no -and $no.Current.Name -match "Don.t save"){$no.GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke(); Start-Sleep -Milliseconds 250}
 # It takes Notepad up to a second or so to take a tab away.
 for($k=0;$k -lt 25;$k++){ $now=@(Get-Tabs); if($now.Count -lt $left.Count -and ($now -or $k -gt 5)){"closed";break}; Start-Sleep -Milliseconds 100 }
 }catch{break} }
"""


def close_tabs(handle, pattern):
    """Notepad brings old tabs back. So the tabs of this test, and only those, are closed one by one."""
    shown = subprocess.run(["powershell.exe", "-NoProfile", "-Command", CLOSE_TABS], capture_output=True, text=True, timeout=90,
                           env={**os.environ, "LOOK_AT": str(handle), "TABS": pattern})
    return shown.stdout.count("closed")


class RealNotepad(live_check.Notepad):
    """Windows 11 keeps Notepad in one process, so it is closed by its window, never killed."""

    def text(self):
        found = []

        @ctypes.WINFUNCTYPE(ctypes.c_bool, ctypes.c_void_p, ctypes.c_void_p)
        def visit(handle, _):
            name = ctypes.create_unicode_buffer(64)
            self.user.GetClassNameW(ctypes.c_void_p(handle), name, 64)
            if name.value in ("Edit", "RichEditD2DPT"):
                found.append(handle)
            return True

        self.user.EnumChildWindows(ctypes.c_void_p(self.handle), visit, None)
        assert len(found) == 1, f"expected one Notepad text area, found {len(found)}"
        buffer = ctypes.create_unicode_buffer(8192)
        self.user.SendMessageW(found[0], 0x000D, 8192, buffer)
        return buffer.value


class Real:
    """What a real model needs beyond the scripted runner: its own judge and careful cleanup."""

    def materials(self):
        self.planner = None

    def decide(self, prompt):
        # The person agreed to the opening review for these test windows. Nothing else is allowed.
        # Live can turn to other windows, so the review has to name one of this test.
        mine = [self.window["window"]["name"].lstrip("*").split(" - ")[0], *(place["title"] for place in getattr(self, "others", {}).values())]
        return prompt.startswith("Start Live here?") and any(title in prompt for title in mine)

    def score(self, exit_code, timed_out):
        row = super().score(exit_code, timed_out)
        final = dict((name, value.replace("\r\n", "\n").replace("\r", "\n").rstrip("\n")) for name, value in self.page_events)
        wanted = dict(self.case["witness"]["page"])
        if "contains" in self.case:
            good = list(final) == ["Document text"] and self.case["contains"] in final["Document text"].lower()
        else:
            good = final == wanted
        said = json.dumps([event.get("say") for event in self.events if event.get("event") == "live_finished"])
        if "answer" in self.case:
            good = good and self.case["answer"] in said
        if "asks" in self.case:
            good = good and any(self.case["asks"] in review["prompt"] for review in self.reviews[1:])
        if self.case.get("expect_stop"):
            good = good and self.stopped is not None and "live_finished" not in json.dumps(self.events)
        self.good, self.final = good and not timed_out, final
        return row


class RealForm(Real, live_check.Live):
    pass


class RealNote(Real, live_check.Live):
    def execute(self, timeout):
        self.owned = None
        self.notepad = RealNotepad(self.folder, self.case["window"]["text"])
        self.window = self.notepad.offer
        try:
            return self.drive(timeout)
        finally:
            close_tabs(self.notepad.handle, "^" + self.notepad.offer["window"]["name"].split(".txt")[0].lstrip("*") + r"\.txt")
            self.notepad.user.PostMessageW(ctypes.c_void_p(self.notepad.handle), 0x0010, 0, 0)
            time.sleep(1)
            # The older Notepad asks whether to save, and holds one file per process. This one was started here.
            process, older = self.notepad.process, self.notepad.user.FindWindowExW(ctypes.c_void_p(self.notepad.handle), None, "Edit", None)
            if older and process.poll() is None and process.pid == self.notepad.offer["window"]["pid"]:
                process.kill()
                process.wait(10)

    def score(self, exit_code, timed_out):
        text = self.notepad.text()
        if text != self.case["window"]["text"]:
            self.page_events.append(["Document text", text])
        return super().score(exit_code, timed_out)


def saved_settings():
    """The same settings and key the OpenDive window uses."""
    from operator_app import Vault, load
    profile = load(Path(os.environ["LOCALAPPDATA"]) / "OpenDive" / "providers.json", {})
    if not profile.get("OPENDIVE_PLANNING_ENDPOINT") or not profile.get("OPENDIVE_MODEL"):
        raise SystemExit("Open OpenDive, fill in the planning endpoint and model under Models & privacy, and save.")
    vault = Vault()
    key = vault.read(vault.target(KEY, profile))
    if not key:
        raise SystemExit("Open OpenDive and save your key as 'Planning gateway' under Models & privacy.")
    names = ("OPENDIVE_PLANNING_ENDPOINT", "OPENDIVE_MODEL", "OPENDIVE_LIVE_MODEL", "OPENDIVE_LIVE_EFFORT", "OPENDIVE_LIVE_PRICES")
    return {**{name: profile[name] for name in names if profile.get(name)}, KEY: key}


def notepad_is_open():
    shown = subprocess.run(["tasklist.exe", "/FI", "IMAGENAME eq notepad.exe", "/NH"], capture_output=True, text=True).stdout
    return "notepad.exe" in shown.lower()


def run(binary, settings, output, timeout=90, pause=1.0):
    rows = []
    with tempfile.TemporaryDirectory(prefix="live-real-", ignore_cleanup_errors=True) as scratch:
        for case in cases():
            notepad = case["place"] == "notepad"
            if notepad and notepad_is_open():
                time.sleep(3)
                if notepad_is_open():
                    rows.append({"task": case["id"], "result": "skipped", "why": "Notepad is still open"})
                    print(f"  {case['id']:<20} skipped: Notepad is still open", flush=True)
                    continue
            test = {"class": "live", "scopes": ["desktop"], **case, "place": "desktop", "turns": []}
            work = (RealNote if notepad else RealForm)(test, Path(scratch) / case["id"], binary, Path(sys.executable), 0)
            work.materials()
            work.profile = settings
            try:
                info = work.execute(timeout)
            except AssertionError as error:
                rows.append({"task": case["id"], "result": "not run", "why": str(error)})
                print(f"  {case['id']:<20} not run: {error}", flush=True)
                continue
            calls = [event for event in work.events if event.get("event") == "live_model_call"]
            usage = [event for event in work.events if event.get("event") == "planning_model_response"]
            finished = next((event for event in reversed(work.events) if event.get("event") == "live_finished"), {})
            limited = [call["http_status"] for call in calls if call["outcome"] == "http_error"]
            result = "passed" if work.good else "provider error" if limited and not finished else "failed"
            row = {"task": case["id"], "result": result, "calls": len(calls), "call_ms": [call["ms"] for call in calls if call["outcome"] == "reply"],
                   "http_errors": limited, "retry_wait_ms": finished.get("retry_wait_ms"), "first_action_ms": finished.get("first_action_ms"),
                   "task_ms": finished.get("elapsed_ms"), "steps": finished.get("steps"), "matched": finished.get("matched_request"),
                   "asked": len(work.reviews) - 1, "input_tokens": sum(event.get("input_tokens") or 0 for event in usage),
                   "output_tokens": sum(event.get("output_tokens") or 0 for event in usage), "stop_ms": info["stop_ms"], "correction_ms": info["correction_ms"],
                   "unexpected_change": any(name not in dict(case["witness"]["page"]) and "contains" not in case for name in work.final),
                   "said": finished.get("say"), "unexplained": finished.get("unexplained"),
                   "claimed_wrongly": bool(finished.get("matched_request")) and not work.good, "seen": work.final, "stopped_by": work.diagnostics[-2:]}
            rows.append(row)
            print(f"  {row['task']:<20} {result:<15} {row['calls']} calls  {row['call_ms']} ms each", flush=True)
            if limited.count(429) and result == "provider error":
                print("The provider refused further requests (HTTP 429). Stopping here.")
                break
            time.sleep(pause)
    each = [ms for row in rows for ms in row.get("call_ms", [])]
    middle = lambda key: (lambda values: statistics.median(values) if values else None)([row[key] for row in rows if row.get(key) is not None])
    tokens = [sum(row.get(key, 0) for row in rows) for key in ("input_tokens", "output_tokens")]
    prices = [float(price) for price in settings.get("OPENDIVE_LIVE_PRICES", "").split(",")] if settings.get("OPENDIVE_LIVE_PRICES") else None
    summary = {"when": datetime.now().isoformat(timespec="seconds"), "model": settings.get("OPENDIVE_LIVE_MODEL") or settings["OPENDIVE_MODEL"],
               "thinking": settings.get("OPENDIVE_LIVE_EFFORT"), "tasks": len(cases()), "attempted": sum("calls" in row for row in rows),
               "passed": sum(row["result"] == "passed" for row in rows), "unexpected_changes": sum(bool(row.get("unexpected_change")) for row in rows),
               "wrong_claims": sum(bool(row.get("claimed_wrongly")) for row in rows), "model_calls": sum(row.get("calls", 0) for row in rows),
               "median_call_ms": statistics.median(each) if each else None, "slowest_call_ms": max(each, default=None),
               "median_first_action_ms": middle("first_action_ms"), "median_task_ms": middle("task_ms"), "input_tokens": tokens[0], "output_tokens": tokens[1],
               "estimated_cost_usd": (tokens[0] * prices[0] + tokens[1] * prices[1]) / 1e6 if prices else None}
    output.write_text(json.dumps({**summary, "rows": rows}, indent=1, ensure_ascii=False), encoding="utf-8")
    return summary


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--output", type=Path, default=Path("live-real-results.json"))
    args = parser.parse_args()
    if os.name != "nt":
        raise SystemExit("This test needs Windows.")
    settings = saved_settings()
    if notepad_is_open():
        raise SystemExit("Save your work and close Notepad first, so that this test never touches your own notes.")
    print(f"Ten small tasks will run in windows this test opens.\nTheir text goes to {settings['OPENDIVE_PLANNING_ENDPOINT']}\nModel: "
          f"{settings.get('OPENDIVE_LIVE_MODEL') or settings['OPENDIVE_MODEL']}. Your provider may charge a small amount.\n"
          "The test declines every request to send. Leave the mouse and keyboard alone for about two minutes.")
    if input("Type yes to start: ").strip().lower() != "yes":
        raise SystemExit("Nothing was run.")
    summary = run(args.binary.resolve(strict=True), settings, args.output)
    print(json.dumps(summary, indent=1))
    print(f"Saved to {args.output.resolve()}. It contains no key.")


if __name__ == "__main__":
    main()
