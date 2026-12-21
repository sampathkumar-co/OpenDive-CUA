"""Exercise approved public research in real tabs through the Windows Workbench."""
import argparse
import base64
import json
import os
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory
from time import perf_counter, sleep
import tkinter as tk
from unittest.mock import patch
from uuid import uuid4

from autonomous_objective_cohort import ENDPOINT, MODEL
from operator_app import Workbench
from test_operator_app import wait


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary",type=Path)
    parser.add_argument("evidence",type=Path)
    mode=parser.add_mutually_exclusive_group()
    mode.add_argument("--transfer",type=Path,metavar="WINDOWS_FIXTURE")
    mode.add_argument("--checkpoint",action="store_true")
    parser.add_argument("--learn",action="store_true")
    parser.add_argument("--case",type=Path,help="Declared independent export case (JSON)")
    parser.add_argument("--model",default=MODEL)
    parser.add_argument("--local-endpoint",help="owned, literal loopback HTTP test provider")
    parser.add_argument("--escalation-test-config",type=Path,help="owned loopback escalation provider configuration")
    parser.add_argument("--deny-escalation",action="store_true")
    parser.add_argument("--recovery-calls",type=int,choices=(0,1,2),default=0)
    parser.add_argument("--phase-timeout",type=int,default=25)
    args=parser.parse_args()
    if args.learn and args.checkpoint:
        parser.error("choose learning or checkpoint verification")
    if args.local_endpoint and not args.local_endpoint.startswith("http://127.0.0.1:"):
        parser.error("local test endpoint must be a literal loopback address")
    escalation=None
    if args.escalation_test_config:
        escalation=json.loads(args.escalation_test_config.read_text(encoding="utf-8"))
        if not args.local_endpoint or not escalation["endpoint"].startswith("http://127.0.0.1:"):
            parser.error("controlled escalation requires two literal loopback endpoints")
    key=None if args.local_endpoint else os.environ["GEMINI_API_KEY"]
    urls=["https://www.rfc-editor.org/rfc/rfc2606.html","https://www.rfc-editor.org/rfc/rfc6761.html"]
    expected="example.com"
    case=None
    if args.case:
        if args.learn and not args.transfer:
            parser.error("declared learning cases require an owned destination window")
        case=json.loads(args.case.read_text(encoding="utf-8-sig"))
        if args.checkpoint and (case.get("discover") or case.get("expect_abstention")):
            parser.error("checkpoint testing requires exact source addresses and a positive objective")
        urls=case["urls"]
        expected=case.get("expected","").casefold()
    with TemporaryDirectory(prefix="opendive-public-research-") as directory:
        base=Path(directory)
        workspace=base/"workspace"
        workspace.mkdir()
        def make_workbench():
            root=tk.Tk()
            root.withdraw()
            app=Workbench(root,args.binary.resolve(strict=True),base/"app-data")
            app.workspace.set(str(workspace))
            app.objective_mode.set(True)
            app.cloud.set(True)
            app.diagnostics.set(True)
            app.fields["OPENDIVE_PLANNING_ENDPOINT"].set(args.local_endpoint or ENDPOINT)
            app.fields["OPENDIVE_MODEL"].set(args.model)
            if args.recovery_calls:
                app.fields["OPENDIVE_RESEARCH_RECOVERY_CALLS"].set(str(args.recovery_calls))
            if escalation:
                app.fields["OPENDIVE_ESCALATION_CONFIG"].set(json.dumps(escalation))
            scope={"urls":urls}
            if case and case.get("discover"):
                scope={"discover":True,"discover_destination":case.get("discover_destination",False)}
            app.set_task_scope("public_research",{**scope,"python":sys.executable})
            return root,app

        root,app=make_workbench()
        attempts=[]
        child=None

        def select_native_window():
            import ctypes
            title=f"Owned research notes {uuid4().hex}"
            witness=base/f"{uuid4().hex}-witness.txt"
            child=subprocess.Popen([str(args.transfer.resolve(strict=True)),title,str(witness),"Receiving note","Status details","normal"])
            win=ctypes.WinDLL("user32",use_last_error=True)
            win.FindWindowW.argtypes=[ctypes.c_wchar_p,ctypes.c_wchar_p]
            win.FindWindowW.restype=ctypes.c_void_p
            win.GetClassNameW.argtypes=[ctypes.c_void_p,ctypes.c_wchar_p,ctypes.c_int]
            win.GetWindowThreadProcessId.argtypes=[ctypes.c_void_p,ctypes.POINTER(ctypes.c_ulong)]
            wait(root,lambda:witness.is_file() and bool(win.FindWindowW(None,title)))
            handle=win.FindWindowW(None,title)
            owner=ctypes.c_ulong()
            win.GetWindowThreadProcessId(handle,ctypes.byref(owner))
            assert owner.value==child.pid
            cls=ctypes.create_unicode_buffer(256)
            if not win.GetClassNameW(handle,cls,256):
                raise RuntimeError("owned research destination class unavailable")
            app.set_task_scope("desktop",{"label":"Owned receiving panel","window":{
                "name":title,"pid":child.pid,"class":cls.value}})
            return child,witness

        try:
            if args.transfer:
                child,witness=select_native_window()
            if case:
                instruction=case["instruction"]
            elif args.transfer:
                instruction="Find the passage from each approved RFC that names example.com as an example domain. Transfer one relevant excerpt per RFC with source URLs into Receiving note."
            else:
                instruction="Find the passage from each approved RFC that names example.com as an example domain. Export one relevant excerpt per RFC with source URLs to a new workspace file named registration-notes.txt."
            def run_phase(checkpoint=None,text=None):
                app.task.set(text or instruction)
                key_target=app.vault.target("OPENDIVE_PLANNING_API_KEY",app.validated_profile())
                events,approvals=[],[]
                handle_event=app.event
                def record(event):
                    events.append(event)
                    handle_event(event)
                def review():
                    if app.pending:
                        prompt=app.pending["prompt"]
                        approvals.append(prompt)
                        if args.deny_escalation and prompt.startswith("Allow one reasoning escalation"):
                            app.deny.invoke()
                        else:
                            app.allow.invoke()
                    return app.process is None
                began=perf_counter()
                with patch.object(app.vault,"read",side_effect=lambda name:key if name==key_target else None), \
                     patch.object(app,"event",side_effect=record):
                    if checkpoint:
                        app.run_task(checkpoint)
                    else:
                        app.run_button.invoke()
                    deadline=perf_counter()+args.phase_timeout
                    while app.process and perf_counter()<deadline:
                        root.update()
                        if review():
                            break
                        sleep(.01)
                    if app.process:
                        app.cancel()
                        wait(root,lambda:app.process is None)
                phase={"verified":app.final_verified,"checkpoint":checkpoint,
                       "elapsed_ms":(perf_counter()-began)*1000,"status":app.status.get(),
                       "model_calls":sum(event.get("event")=="model_call_attempt" for event in events),
                       "tokens":app.tokens,"events":events,"approvals":approvals,
                       "output_exists":(workspace/"registration-notes.txt").exists(),
                       "diagnostics":[app.timeline.item(i,"values")[2] for i in app.timeline.get_children()
                                      if app.timeline.item(i,"values")[1]=="Diagnostics"]}
                attempts.append(phase)
                return phase

            started=perf_counter()
            learned_ok=True
            filename="registration-notes.txt"
            if args.learn:
                app.learn.set(True)
                trained=run_phase()
                app.learn.set(False)
                output_match=False
                worked=trained
                if trained["verified"]:
                    if args.transfer:
                        first=witness.read_text(encoding="utf-8-sig").splitlines()
                        child.terminate()
                        child.wait(timeout=5)
                        child,witness=select_native_window()
                        worked=run_phase()
                        second=witness.read_text(encoding="utf-8-sig").splitlines()
                        output_match=first==second and first[0]!=base64.b64encode(b"initial").decode("ascii")
                    else:
                        filename="registration-review.txt"
                        worked=run_phase(text=instruction.replace("registration-notes.txt",filename))
                        paths=(workspace/"registration-notes.txt",workspace/filename)
                        output_match=all(p.is_file() for p in paths) and paths[0].read_bytes()==paths[1].read_bytes()
                learned_ok=(trained["verified"] and worked["verified"] and output_match and
                    any(event.get("learned") for event in trained["events"]) and
                    any(event.get("reused") for event in worked["events"]) and
                    worked["model_calls"]==int(bool(args.transfer)))
                checkpoint_ok=True
            elif args.checkpoint:
                pause=run_phase({"mode":"pause","name":"research-verification.json"})
                worked=pause
                checkpoint_ok=False
                if not pause["verified"] and not pause["output_exists"] and any(
                    event.get("event")=="public_research_paused" for event in pause["events"]
                ):
                    app.close()
                    root,app=make_workbench()
                    checkpoint={"mode":"resume","name":"research-verification.json"}
                    worked=run_phase(checkpoint)
                    output_path=workspace/"registration-notes.txt"
                    if worked["verified"] and output_path.is_file():
                        written=output_path.read_bytes()
                        replay=run_phase(checkpoint)
                        checkpoint_ok=(not replay["verified"] and output_path.is_file() and
                            output_path.read_bytes()==written and replay["model_calls"]==0)
            else:
                worked=run_phase()
                checkpoint_ok=True
            elapsed=(perf_counter()-started)*1000
            if args.transfer:
                contents=[base64.b64decode(line).decode("utf-8") for line in witness.read_text(encoding="utf-8-sig").splitlines()[:2]]
                actual=contents[0]
                untouched=contents[1]=="initial"
            else:
                output=workspace/filename
                actual=output.read_text(encoding="utf-8") if output.is_file() else ""
                untouched=True
            required=case.get("required",[]) if case else []
            minimum=case.get("minimum_occurrences",2) if case else 2
            passed=(worked["verified"] and untouched and checkpoint_ok and learned_ok and
                    all(url in actual for url in urls) and (not expected or actual.casefold().count(expected)>=minimum)
                    and all(term.casefold() in actual.casefold() for term in required))
            if case and case.get("expect_abstention"):
                refused=case.get("stop_diagnostics",["planner abstained from the public research objective",
                         "verified source text does not establish the requested research outcome"])
                passed=(not worked["verified"] and not output.exists() and worked["model_calls"]>=1
                    and any(reason in item for item in worked["diagnostics"] for reason in refused))
            result={"verified":passed,"transfer":bool(args.transfer),"checkpoint":args.checkpoint,"learned_replay":args.learn,
                "objective":instruction,"actual":actual,"elapsed_ms":elapsed,
                "model_calls":sum(phase["model_calls"] for phase in attempts),
                "tokens":sum(phase["tokens"] for phase in attempts),"attempts":attempts}
            args.evidence.write_text(json.dumps(result,indent=2)+chr(10),encoding="utf-8")
            print("Workbench public research verified",passed,flush=True)
            return 0 if passed else 1
        finally:
            if child:
                child.terminate()
                child.wait(timeout=5)
            app.close()


if __name__=="__main__":
    raise SystemExit(main())
