"""Verify a read-only installed-app objective with an independent UIA client."""
import argparse
from ctypes import WinDLL
import json
import os
from pathlib import Path
from tempfile import TemporaryDirectory
from time import perf_counter, sleep
import tkinter as tk
from unittest.mock import patch

from pywinauto import Desktop
import win32gui
import win32process

from autonomous_objective_cohort import ENDPOINT, MODEL
from operator_app import Workbench


def named_windows(name):
    handles = []
    def inspect(handle, _):
        if win32gui.IsWindowVisible(handle) and win32gui.GetWindowText(handle)==name:
            handles.append(handle)
    win32gui.EnumWindows(inspect, None)
    return handles


def run(args, case):
    desktop = Desktop(backend="uia")
    if named_windows(case["window_title"]):
        return {"verified":False, "blocked":"matching window already open; refusing to reuse",
                "elapsed_ms":0, "model_calls":0, "tokens":0}
    with TemporaryDirectory(prefix="opendive-installed-objective-") as directory:
        base=Path(directory)
        workspace=base/"workspace"
        workspace.mkdir()
        root=tk.Tk()
        root.withdraw()
        app=Workbench(root,args.binary.resolve(strict=True),base/"app-data")
        app.workspace.set(str(workspace))
        app.objective_mode.set(True)
        app.cloud.set(True)
        app.diagnostics.set(True)
        app.fields["OPENDIVE_PLANNING_ENDPOINT"].set(ENDPOINT)
        app.fields["OPENDIVE_MODEL"].set(args.model)
        app.route_offer={"launch_app":case["application"]}
        app.task.set(case["instruction"])
        key_target=app.vault.target("OPENDIVE_PLANNING_API_KEY",app.validated_profile())
        key=os.environ["GEMINI_API_KEY"]
        events,approvals=[],[]
        original_event=app.event
        def record(event):
            events.append(event)
            original_event(event)
        def witness():
            event=next((row for row in events if row.get("event")=="native_objective_application_ready"),{})
            handles=[handle for handle in named_windows(case["window_title"])
                     if win32process.GetWindowThreadProcessId(handle)[1]==event.get("application_pid")]
            if len(handles)!=1:
                return None, []
            window=desktop.window(handle=handles[0])
            elements=window.descendants()
            if args.preflight and case.get("witness_search"):
                matches=[{"id":element.element_info.automation_id,"text":element.window_text()}
                         for element in elements if case["witness_search"].casefold() in (
                             element.element_info.automation_id+" "+element.window_text()).casefold() and element.is_visible()]
            else:
                matches=[element.window_text() for element in elements
                         if element.element_info.automation_id==case["witness_automation_id"] and element.is_visible()]
            return handles[0],matches
        began=perf_counter()
        clipboard=WinDLL("user32").GetClipboardSequenceNumber
        clipboard_before=clipboard()
        before=[]
        confirmed=[]
        owned=None
        supervised=False
        try:
            with patch.object(app.vault,"read",side_effect=lambda name:key if name==key_target else None), \
                 patch.object(app,"event",side_effect=record):
                app.run_button.invoke()
                deadline=perf_counter()+60
                while app.process and perf_counter()<deadline:
                    root.update()
                    if app.pending:
                        prompt=app.pending["prompt"]
                        allowed=prompt.startswith(("Discover installed Windows applications",
                            "Inspect the selected Windows application","Inspect live controls","Check the previously approved native outcomes"))
                        if prompt.startswith("Activate this exact Windows application"):
                            action=json.loads(prompt.split("instance. ",1)[1])
                            allowed=action.get("app",{}).get("name")==case["application"] and not named_windows(case["window_title"])
                        if prompt.startswith("Launch this exact supervised Windows system application"):
                            action=json.loads(prompt.split("? ",1)[1])
                            allowed=action.get("identity",{}).get("name")==case["application"] and not named_windows(case["window_title"])
                            supervised=allowed
                        if prompt.startswith("Send the approved instruction and control labels"):
                            owned,before=witness()
                            allowed=not args.preflight and owned is not None and len(before)==1
                        if prompt.startswith("Approve these Windows outcome requirements"):
                            goals=json.loads(prompt.split("approval. ",1)[1])["requirements"]
                            confirmed_handle,confirmed=witness()
                            allowed=(confirmed_handle==owned and confirmed==before and len(goals)==1
                                     and goals[0].get("kind")=="read" and not goals[0].get("output"))
                        approvals.append({"prompt":prompt,"allowed":allowed})
                        (app.allow if allowed else app.deny).invoke()
                    sleep(.01)
                if app.process:
                    app.cancel()
                    wait=perf_counter()+4
                    while app.process and perf_counter()<wait:
                        root.update()
                        sleep(.01)
            handle,after=witness()
            report=next((event for event in events if event.get("event")=="native_objective_verified"),{})
            reads=report.get("reads",[])
            expected=case.get("expected_text")
            life_ok=(handle is None and not named_windows(case["window_title"])) if supervised else (
                handle==owned and before==after)
            clipboard_unchanged=clipboard_before==clipboard()
            verified=bool(app.final_verified and owned and life_ok and len(before)==1 and before==confirmed
                      and len(reads)==1 and reads[0]["text"]==before[0] and (expected is None or before==[expected])
                      and clipboard_unchanged and not list(workspace.iterdir()))
            prepared=bool(owned and before and args.preflight and not report)
            return {"verified":verified,"prepared":prepared,"elapsed_ms":(perf_counter()-began)*1000,
                    "model_calls":sum(event.get("event")=="model_call_attempt" for event in events),"tokens":app.tokens,
                    "witness_before":before,"witness_before_action":confirmed,"witness_after":after,
                    "supervised_scope_closed":supervised and life_ok,"clipboard_unchanged":clipboard_unchanged,
                    "events":events,"approvals":approvals,
                    "diagnostics":[app.timeline.item(entry,"values")[2] for entry in app.timeline.get_children()
                                   if app.timeline.item(entry,"values")[1]=="Diagnostics"]}
        finally:
            # Close only the disposable window observed during this approved launch.
            if owned and named_windows(case["window_title"])==[owned]:
                opener=next((row for row in events if row.get("event")=="native_objective_application_ready"),{})
                if win32process.GetWindowThreadProcessId(owned)[1]==opener.get("application_pid"):
                    win32gui.PostMessage(owned,16,0,0)
            app.close()


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary",type=Path)
    parser.add_argument("evidence",type=Path)
    parser.add_argument("--case",type=Path,required=True)
    parser.add_argument("--model",default=MODEL)
    parser.add_argument("--preflight",action="store_true")
    args=parser.parse_args()
    result=run(args,json.loads(args.case.read_bytes()))
    args.evidence.write_text(json.dumps(result,indent=2)+"\n",encoding="utf-8")
    return 0 if result["verified"] or result.get("prepared") else 1


if __name__=="__main__":
    raise SystemExit(main())
