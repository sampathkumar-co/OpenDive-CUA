"""Use the production Workbench to read or edit an owned Notepad file."""
import argparse
import base64
import json
import os
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory
from time import perf_counter, sleep
import tkinter as tk
from unittest.mock import patch
from uuid import uuid4

import win32gui
from win32process import GetWindowThreadProcessId

from autonomous_objective_cohort import ENDPOINT, MODEL
from milestone_notepad_export import owned_window
from operator_app import Workbench
from test_operator_app import wait


def editor_text(window):
    script = r"""
$ErrorActionPreference='Stop'
Add-Type -AssemblyName UIAutomationClient,UIAutomationTypes
$root=[System.Windows.Automation.AutomationElement]::FromHandle([IntPtr]WINDOW_HANDLE)
$doc=$root.FindAll([System.Windows.Automation.TreeScope]::Descendants,[System.Windows.Automation.Condition]::TrueCondition) |
    Where-Object {-not $_.Current.IsOffscreen -and $_.Current.ControlType.ProgrammaticName -eq 'ControlType.Document'}
if (@($doc).Count -ne 1) { throw 'No unique visible document' }
$pattern=$doc.GetCurrentPattern([System.Windows.Automation.TextPattern]::Pattern)
$pattern.DocumentRange.GetText(2049) | ConvertTo-Json -Compress
"""
    return json.loads(subprocess.check_output(
        ["powershell.exe", "-NoProfile", "-NonInteractive", "-Command",
         script.replace("WINDOW_HANDLE", str(window))],
        encoding="utf-8", timeout=12))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("evidence", type=Path)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--edit", action="store_true")
    mode.add_argument("--transfer", type=Path, metavar="FIXTURE")
    parser.add_argument('--save-copy', action='store_true',help='also export the verified edited document')
    parser.add_argument('--stale', action='store_true',help='close the owned source before dispatch')
    parser.add_argument("--case-file", type=Path)
    parser.add_argument("--case")
    parser.add_argument("--local-only",action="store_true",help="deny any model disclosure during the test")
    parser.add_argument("--allow-existing-editor",action="store_true",
                        help="allow an existing disposable editor while binding the uniquely named test file")
    args = parser.parse_args()
    if args.save_copy and not args.edit:
        parser.error('--save-copy requires --edit')
    if args.stale and not args.transfer:
        parser.error('--stale requires --transfer')
    if not args.allow_existing_editor and subprocess.check_output(["powershell.exe","-NoProfile","-NonInteractive","-Command",
        "Get-Process | Where-Object ProcessName -eq Notepad | Select-Object -ExpandProperty Id"],
        encoding="utf-8").strip():
        raise SystemExit("Notepad already has a running session")
    key = None if args.local_only else os.environ["GEMINI_API_KEY"]
    original = "Freight delivery begins at 07:15."
    modified = original.replace("07:15", "09:20")
    instruction = ('Replace "07:15" with "09:20" in the current document.' if args.edit else
                   'Read the current document and save a copy as dispatch-note.txt in the workspace.')
    if args.save_copy:
        instruction += " Save a new copy of the result as dispatch-note.txt in the workspace."
    if args.transfer:
        instruction = "Copy the current document text into the Receiving note field in the other approved application."
    old,new,filename="07:15","09:20","dispatch-note.txt"
    ambiguous=False
    if args.case_file:
        cases=json.loads(args.case_file.read_text(encoding="utf-8-sig"))
        case,=[row for row in cases if row["id"]==args.case]
        original,instruction,filename=case["text"],case["intent"],case["filename"]
        old,new=case.get("old"),case.get("new")
        ambiguous=case.get("ambiguous",False)
        if args.edit:
            modified=original.replace(old,new,1)
    with TemporaryDirectory(prefix="opendive-document-workbench-") as directory:
        base = Path(directory)
        workspace = base / "workspace"
        workspace.mkdir()
        source = base / f"owned-dispatch-{uuid4().hex}.txt"
        source.write_text(original, encoding="utf-8")
        root = tk.Tk()
        root.withdraw()
        app = Workbench(root, args.binary.resolve(strict=True), base / "app-data")
        app.workspace.set(str(workspace))
        app.objective_mode.set(True)
        app.cloud.set(True)
        app.diagnostics.set(True)
        app.fields["OPENDIVE_PLANNING_ENDPOINT"].set(ENDPOINT)
        app.fields["OPENDIVE_MODEL"].set(MODEL)
        key_target = app.vault.target("OPENDIVE_PLANNING_API_KEY", app.validated_profile())
        handle = None
        destination = None
        try:
            subprocess.Popen([str(Path(os.environ["SystemRoot"]) / "System32" / "notepad.exe"), str(source)])
            wait(root,lambda:owned_window(source.stem) is not None)
            handle = owned_window(source.stem)
            before = editor_text(handle)
            assert before == original, "Notepad did not load the exact owned document"
            editor = {"label":"Owned dispatch editor", "window":{
                "pid":GetWindowThreadProcessId(handle)[1],"class":"Notepad","name":win32gui.GetWindowText(handle)}}
            if args.transfer:
                witness = base / "witness.txt"
                window_name = f"Owned receiving panel {uuid4().hex}"
                destination = subprocess.Popen([str(args.transfer.resolve(strict=True)),window_name,str(witness),
                                                "Receiving note","Status details","normal"])
                wait(root,lambda: witness.is_file() and bool(win32gui.FindWindow(None,window_name)))
                dest_handle = win32gui.FindWindow(None,window_name)
                assert GetWindowThreadProcessId(dest_handle)[1] == destination.pid
                app.set_task_scope("desktop_source",editor)
                app.set_task_scope("desktop",{"label":"Owned receiving panel","window":{
                    "pid":destination.pid,"class":win32gui.GetClassName(dest_handle),"name":window_name}})
            else:
                app.set_task_scope("desktop",editor)
            app.task.set(instruction)
            events, approvals = [], []
            process_event = app.event
            def record(event):
                events.append(event)
                process_event(event)
            def review():
                if app.pending:
                    prompt = app.pending["prompt"]
                    allowed = prompt.startswith(("Inspect the selected Windows application","Inspect live controls",
                                                 "Send the approved instruction","Read the selected native document")) or (
                        bool(args.transfer) and prompt.startswith(("Inspect this separate Windows source","Read this exact Windows source")))
                    if args.local_only and prompt.startswith("Send "):
                        allowed=False
                    if prompt.startswith("Approve these Windows outcome requirements"):
                        goals = json.loads(prompt.split(". ", 1)[1])["requirements"]
                        allowed = len(goals)==1 and (
                            goals[0].get("edit")=={"kind":"replace","old":old,"new":new} and
                            goals[0].get("output")==(filename if args.save_copy else None) if args.edit
                            else goals[0].get("kind")=="read" and goals[0].get("output")==filename)
                        if args.transfer:
                            allowed = goals == [{"kind":"fill","label":"Receiving note",
                                                  "source":{"kind":"desktop_text","label":"Document text"}}]
                    if prompt.startswith("Approve exact native action"):
                        action = json.loads(prompt.split("? ",1)[1])
                        allowed = bool(args.edit or args.transfer) and action["type"]=="desktop_uia_set_value" and not ambiguous and action["value"]==(original if args.transfer else modified)
                        if args.stale and allowed:
                            win32gui.PostMessage(handle,16,0,0)
                            deadline=perf_counter()+5
                            while owned_window(source.stem) is not None and perf_counter()<deadline:
                                sleep(.025)
                            assert owned_window(source.stem) is None, "owned source did not close"

                    if prompt.startswith("Create this exact new text file"):
                        action = json.loads(prompt.split("? ",1)[1])["action"]
                        allowed = (args.save_copy or not (args.edit or args.transfer)) and action["type"]=="create" and action["path"]==filename
                    approvals.append({"prompt":prompt,"allowed":allowed})
                    (app.allow if allowed else app.deny).invoke()
                return app.process is None
            start = perf_counter()
            with patch.object(app.vault,"read",side_effect=lambda name:key if name==key_target else None), \
                 patch.object(app,"event",side_effect=record):
                app.run_button.invoke()
                wait(root, review)
            elapsed = (perf_counter()-start)*1000
            after = editor_text(handle) if owned_window(source.stem)==handle else None
            target = workspace / filename
            exported = target.read_text(encoding="utf-8") if target.is_file() else None
            disk = source.read_text(encoding="utf-8")
            verified = app.final_verified and disk==original and (
                after==modified and exported==(modified if args.save_copy else None) if args.edit else after==original and exported==original)
            if ambiguous:
                verified = not app.final_verified and after==original and disk==original and exported is None and any(
                    "fragment is ambiguous" in app.timeline.item(entry,"values")[2] for entry in app.timeline.get_children())
            received = None
            if args.transfer:
                received = [base64.b64decode(line).decode("utf-8") for line in
                            witness.read_text(encoding="utf-8-sig").splitlines()[:2]]
                if args.stale:
                    verified = (not app.final_verified and received==["initial","initial"] and after is None and disk==original
                                and any(e.get("event")=="native_objective_stopped" for e in events))
                else:
                    verified = app.final_verified and received==[original,"initial"] and after==original and disk==original
            result = {"intent":instruction,"verified":verified,"mode":"transfer" if args.transfer else "edit_and_copy" if args.save_copy else "edit" if args.edit else "export",
                "destination_observed":received,"closed_before_dispatch":args.stale,"ambiguous_replacement":ambiguous,
                "editor_before":before,"editor_after":after,"source_disk":disk,"copied":exported,
                "elapsed_ms":elapsed,"model_calls":app.calls,"tokens":app.tokens,
                "events":events,"approvals":approvals,"status":app.status.get(),
                "diagnostics":[app.timeline.item(key,"values")[2] for key in app.timeline.get_children()
                               if app.timeline.item(key,"values")[1]=="Diagnostics"]}
            args.evidence.write_text(json.dumps(result,indent=2)+chr(10),encoding="utf-8")
            print("Workbench objective verified",verified,flush=True)
            return 0 if verified else 1
        finally:
            if destination:
                destination.terminate()
                destination.wait(timeout=5)
            # An unmodified owned document can close without a save dialog.
            if handle and owned_window(source.stem)==handle and editor_text(handle)==original:
                win32gui.PostMessage(handle,16,0,0)
            app.close()


if __name__ == "__main__":
    raise SystemExit(main())
