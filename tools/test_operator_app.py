"""Exercise actual Windows workbench controls against the compiled broker."""
import argparse
import csv
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
import time
import tkinter as tk
import uuid

from operator_app import Workbench


def wait(root,predicate):
    deadline=time.monotonic()+25
    while time.monotonic()<deadline:
        root.update()
        if predicate():
            return
        time.sleep(.01)
    raise AssertionError("workbench did not reach the expected runtime state")


def approve_all(app):
    def approve():
        if app.pending:
            app.allow.invoke()
        return app.process is None
    wait(app.root,approve)


def main():
    parser=argparse.ArgumentParser()
    parser.add_argument("binary",type=Path)
    parser.add_argument("evidence",type=Path)
    args=parser.parse_args()
    args.evidence.mkdir(parents=True,exist_ok=False)
    assert os.name=="nt"
    rows=[]
    with tempfile.TemporaryDirectory(prefix="opendive-workbench-") as temp:
        base=Path(temp)
        workspace,data=base/"workspace",base/"app-data"
        workspace.mkdir()
        (workspace/"north.txt").write_text("private fixture content",encoding="utf-8")
        (workspace/"west.txt").write_text("different content",encoding="utf-8")
        sid=next(csv.reader(subprocess.check_output(["whoami.exe","/user","/fo","csv","/nh"],text=True).splitlines()))[1].strip()
        assert re.fullmatch(r"S-1-(?:\d+-)*\d+",sid)
        subprocess.run(["icacls.exe",str(base),"/grant",f"*{sid}:RX"],check=True,capture_output=True)
        subprocess.run(["icacls.exe",str(workspace),"/grant",f"*{sid}:(OI)(CI)RX","/T"],check=True,capture_output=True)
        root=tk.Tk()
        root.withdraw()
        app=Workbench(root,args.binary.resolve(strict=True),data)
        app.workspace.set(str(workspace))
        app.learn.set(True)
        app.retain.set(True)
        app.task.set("Check if north.txt exists")
        app.run_button.invoke()
        wait(root,lambda:app.pending is not None)
        app.pause_button.invoke()
        approval=app.pending["id"]
        app.allow.invoke()
        root.update()
        assert app.pending["id"]==approval and app.paused
        app.pause_button.invoke()
        approve_all(app)
        assert app.final_verified and app.calls==0 and app.checks==1
        rows.append("paused consent, approved execution and stored skill")

        app.learn.set(False)
        app.task.set("Check if west.txt exists")
        app.run_button.invoke()
        approve_all(app)
        assert app.final_verified and app.calls==0 and app.checks==1
        rows.append("verified new local binding")

        app.skill(False)
        approve_all(app)
        keys=app.skills.get_children()
        assert len(keys)==1 and app.recipes[keys[0]]["route"]=="filesystem"
        app.skills.selection_set(keys[0])
        app.inspect_skill()
        assert "relative_path" in app.review.get("1.0","end")
        app.skill(True)
        approve_all(app)
        assert not app.skills.get_children()
        rows.append("live skill library, inspect and consented deletion")

        app.task.set("Check if north.txt exists")
        app.run_button.invoke()
        wait(root,lambda:app.pending is not None)
        app.cancel_button.invoke()
        wait(root,lambda:app.process is None)
        assert not app.final_verified and app.status.get()=="Stopped"
        rows.append("cooperative cancellation while awaiting consent")

        app.run_button.invoke()
        wait(root,lambda:app.pending is not None)
        app.cancel(True)
        wait(root,lambda:app.process is None)
        assert not app.final_verified and app.status.get()=="Stopped"
        rows.append("emergency stop during consent")

        history=(data/"history.json").read_text(encoding="utf-8")
        assert "north.txt" not in history and "west.txt" not in history and "fixture content" not in history
        assert len(json.loads(history))==4
        rows.append("history persists only result metadata")

        target="OpenDive/Test/"+uuid.uuid4().hex
        try:
            app.vault.write(target,"synthetic-test-key")
            assert app.vault.read(target)=="synthetic-test-key"
        finally:
            app.vault.delete(target)
        assert app.vault.read(target) is None
        rows.append("Windows Credential Manager round trip and deletion")

        app.fields["OPENDIVE_VISION_CONFIG"].set('{"primary":{"provider":"compatible","model":"fixture","endpoint":"https://example.test/v1/chat/completions"}}')
        app.start(["vision-providers"])
        wait(root,lambda:app.process is None)
        profile=app.review.get("1.0","end")
        assert "fixture" in profile and "example.test" in profile,profile
        rows.append("perception configuration from production runtime")
        app.close()
    summary={"cases":len(rows),"passed":len(rows),"verified":rows,"qualification":False}
    (args.evidence/"summary.json").write_text(json.dumps(summary,indent=2),encoding="utf-8")
    print(json.dumps(summary))


if __name__=="__main__":
    main()
