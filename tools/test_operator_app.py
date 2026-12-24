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

from unittest.mock import patch

import operator_app
from operator_app import Vault, Workbench
from operator_voice import Controls, Conversation, VOICE_KEY
from test_live_bar import Memory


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
    verified_timings=[]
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
        # The keys of whoever runs this stay out of it.
        with patch.object(operator_app,"Vault",Memory):
            app=Workbench(root,args.binary.resolve(strict=True),data)
        app.workspace.set(str(workspace))
        assert app.voice.model.get() == "gemini-4-live"
        assert app.validated_profile()["OPENDIVE_VISION_CALL_LIMIT"] == "2"
        app.voice.env_key.set(True)
        with patch.dict(os.environ, {"GEMINI_API_KEY": "synthetic-voice-key-test-01"}), \
             patch("operator_voice.messagebox.askyesno", return_value=False), \
             patch("operator_voice.GeminiLive.connect") as connect:
            app.voice.start()
            assert app.voice.controls is None
            connect.assert_not_called()
        rows.append("declined Gemini consent creates no voice session")
        app.voice.controls = Controls()
        app.voice.publish("draft", "Check if north.txt exists")
        wait(root, lambda: app.voice.transcript.get() == "Check if north.txt exists")
        app.voice.use_draft()
        assert app.task.get() == "Check if north.txt exists"
        assert app.process is None and app.pending is None
        app.voice.stop()
        rows.append("voice transcript fills draft without starting execution")

        fixture=tk.Toplevel(root)
        fixture_title=f"Owned editor {uuid.uuid4().hex}"
        fixture.title(fixture_title)
        tk.Label(fixture,text="Owned window picker fixture").pack()
        root.update()
        app.choose_scope()
        scope=next(child for child in root.winfo_children()
                   if isinstance(child,tk.Toplevel) and child.title()=="Task scope")
        pane,=scope.winfo_children()
        next(button for button in pane.winfo_children() if button.cget("text")=="Windows window").invoke()
        approve_all(app)
        wait(root,lambda:any(isinstance(child,tk.Toplevel) and child.title()=="Choose a Windows application"
                             for child in root.winfo_children()))
        picker=next(child for child in root.winfo_children()
                    if isinstance(child,tk.Toplevel) and child.title()=="Choose a Windows application")
        pane,=picker.winfo_children()
        listing=next(child for child in pane.winfo_children() if isinstance(child,tk.Listbox))
        own_index,=[index for index,item in enumerate(listing.get(0,"end")) if item.startswith(fixture_title+"  ")]
        listing.selection_set(own_index)
        next(child for child in pane.winfo_children() if child is not listing).invoke()
        assert app.route_offer["desktop"]["window"]["name"]==fixture_title
        assert app.route_offer["desktop"]["window"]["pid"]==os.getpid()
        assert app.route_offer["desktop"]["window"]["class"]
        assert app.calls==0 and not app.final_verified and app.process is None
        app.route_offer=None
        app.target.set("Workspace files")
        fixture.destroy()
        rows.append("Windows scope was selected from a consented broker inventory")

        app.route_offer={"browser":{"label":"Owned test page","origin":"http://127.0.0.1:12345",
                                    "url":"http://127.0.0.1:12345/form","expected_title":"Owned test form",
                                    "python":os.path.abspath(os.sys.executable)}}
        app.cloud.set(True)
        app.objective_mode.set(True)
        app.set_voice_draft("Prepare the form for the morning delivery",time.monotonic())
        app.run_button.invoke()
        wait(root,lambda:app.pending is not None)
        assert app.pending["prompt"].startswith("Authorize this objective within these scopes?")
        app.deny.invoke()
        wait(root,lambda:app.process is None)
        assert not app.final_verified and app.calls==0
        app.cloud.set(False)
        app.objective_mode.set(False)
        app.route_offer=None
        rows.append("synthetic transcript reached the production objective broker and navigation denial stopped it")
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
        verified_timings.append(app.last_verified_timing)
        rows.append("paused consent, approved execution and stored skill")

        app.learn.set(False)
        app.task.set("Check if west.txt exists")
        app.run_button.invoke()
        approve_all(app)
        assert app.final_verified and app.calls==0 and app.checks==1
        verified_timings.append(app.last_verified_timing)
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
        with patch.dict(os.environ, {"GEMINI_API_KEY": "synthetic-voice-key-test-02", VOICE_KEY: "synthetic"}):
            env = app.environment(True, app.stop_event)
            assert "GEMINI_API_KEY" not in env and VOICE_KEY not in env
        with patch("operator_voice.GeminiLive") as live:
            app.voice.controls = Controls()
            conversation = Conversation(live, app.voice.controls, app.voice.publish)
            conversation.waiting = True
            conversation.incoming({"serverContent": {
                "inputTranscription": {"text": "Stop now."}, "turnComplete": True}})
        wait(root,lambda:app.process is None)
        assert not app.final_verified and app.status.get()=="Stopped"
        rows.append("final voice stop cancels the actual broker during consent")

        history=(data/"history.json").read_text(encoding="utf-8")
        assert "north.txt" not in history and "west.txt" not in history and "fixture content" not in history
        assert len(json.loads(history))==4
        rows.append("history persists only result metadata")

        # Only on a build machine. Nobody else's Credential Manager is written to by a test.
        if os.environ.get("CI"):
            vault,target=Vault(),"OpenDive/Test/"+uuid.uuid4().hex
            try:
                vault.write(target,"synthetic-test-key")
                assert vault.read(target)=="synthetic-test-key"
            finally:
                vault.delete(target)
            assert vault.read(target) is None
            rows.append("Windows Credential Manager round trip and deletion")

        app.fields["OPENDIVE_VISION_CALL_LIMIT"].set("0")
        app.fields["OPENDIVE_VISION_CONFIG"].set('{"primary":{"provider":"compatible","model":"fixture","endpoint":"https://example.test/v1/chat/completions"}}')
        app.start(["vision-providers"])
        wait(root,lambda:app.process is None)
        profile=app.review.get("1.0","end")
        assert "fixture" in profile and "example.test" in profile and '"configured_visual_call_limit": 0' in profile,profile
        rows.append("perception configuration from production runtime")
        app.close()
    assert all(row and row["submission_to_verified_ms"]>0 for row in verified_timings)
    summary={"cases":len(rows),"passed":len(rows),"verified":rows,"verified_timings":verified_timings,"qualification":False}
    (args.evidence/"summary.json").write_text(json.dumps(summary,indent=2),encoding="utf-8")
    print(json.dumps(summary))


if __name__=="__main__":
    main()
