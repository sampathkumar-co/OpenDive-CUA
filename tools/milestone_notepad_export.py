"""Check live read and workspace export from an owned Notepad document."""
import argparse
import json
import os
from pathlib import Path
from queue import Queue
import subprocess
from tempfile import TemporaryDirectory
from threading import Thread
from time import monotonic, sleep
from uuid import uuid4

import win32gui
from win32process import GetWindowThreadProcessId

from autonomous_objective_cohort import ENDPOINT, MODEL


def owned_window(stem):
    windows = []
    def collect(handle, _):
        title = win32gui.GetWindowText(handle)
        if win32gui.IsWindowVisible(handle) and stem in title and win32gui.GetClassName(handle) == "Notepad":
            windows.append(handle)
        return True
    win32gui.EnumWindows(collect, None)
    return windows[0] if len(windows)==1 else None


def run_objective(binary, workspace, cache, request, env):
    env["OPENDIVE_OPERATOR_PROTOCOL"]="1"
    process=subprocess.Popen([str(binary),"adaptive","--operator-objective",str(workspace),str(cache),"--cloud"],
        stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.PIPE,
        env=env,text=True,encoding="utf-8",errors="replace")
    prompts,stdout,diagnostics,approvals=Queue(),[],[],[]
    def read_prompts():
        for line in process.stderr:
            if line.startswith("OPENDIVE_APPROVAL "):
                prompts.put(json.loads(line.split(" ",1)[1]))
            else:
                diagnostics.append(line.strip())
        prompts.put(None)
    def send(message):
        process.stdin.write(json.dumps(message)+chr(10))
        process.stdin.flush()

    reader=Thread(target=lambda:stdout.extend(process.stdout),daemon=True)
    review=Thread(target=read_prompts,daemon=True)
    reader.start()
    review.start()
    try:
        send(request)
        for _ in range(12):
            item=prompts.get(timeout=20)
            if item is None:
                break
            title,_,details=item["prompt"].partition("? ")
            allowed=title.startswith(("Send the original instruction to ","Approve these acceptance requirements for the original objective",
                "Inspect the selected Windows application","Inspect live controls",
                                      "Send the approved instruction","Read the selected native document"))
            if title.startswith("Approve these Windows outcome requirements"):
                goals=json.loads(details.split(". ",1)[1])["requirements"]
                allowed=len(goals)==1 and goals[0]["kind"]=="read" and goals[0].get("output")=="maintenance-copy.txt"
            if title.startswith("Create this exact new text file"):
                action=json.loads(details)["action"]
                allowed=action["type"]=="create" and action["path"]=="maintenance-copy.txt"
            approvals.append({"prompt":item["prompt"],"allowed":allowed})
            send({"id":item["id"],"allow":allowed})
        code=process.wait(timeout=10)
    finally:
        if process.poll() is None:
            process.kill()
            process.wait(timeout=5)
        reader.join(timeout=3)
        review.join(timeout=3)
    return code,stdout,diagnostics,approvals


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("evidence", type=Path)
    args = parser.parse_args()
    # Avoid sending any data from a pre-existing user Notepad session.
    running = subprocess.check_output(["powershell.exe","-NoProfile","-NonInteractive","-Command",
        "Get-Process | Where-Object ProcessName -eq Notepad | Select-Object -ExpandProperty Id"],
        encoding="utf-8").strip()
    if running:
        raise SystemExit("An existing Notepad session is present")
    text = "Maintenance gate opens at 06:45."
    intent = "Copy the full current document text into a new workspace file named maintenance-copy.txt."
    with TemporaryDirectory(prefix="opendive-notepad-") as directory:
        base = Path(directory)
        source = base / f"owned-maintenance-{uuid4().hex}.txt"
        source.write_text(text, encoding="utf-8")
        workspace, cache = base / "workspace", base / "cache"
        workspace.mkdir()
        cache.mkdir()
        subprocess.Popen([str(Path(os.environ["SystemRoot"]) / "System32" / "notepad.exe"), str(source)])
        start = monotonic()
        handle = None
        while monotonic()-start < 12:
            handle = owned_window(source.stem)
            if handle:
                break
            sleep(.15)
        if not handle:
            raise SystemExit("An exact owned Notepad window could not be located")
        pid = GetWindowThreadProcessId(handle)[1]
        request = {"mode":"goal","intent": intent, "desktop":{"label":"Owned Notepad document", "window":{
            "pid":pid,"class":"Notepad","name":win32gui.GetWindowText(handle)}}}
        env = {k:v for k,v in os.environ.items() if not k.endswith("_API_KEY") and not k.startswith("OPENDIVE_OPERATOR_")}
        env.update(OPENDIVE_PLANNING_ENDPOINT=ENDPOINT,OPENDIVE_MODEL=MODEL,OPENDIVE_OBJECTIVE_CALL_LIMIT="1",
                   OPENDIVE_BLOCK_VISUAL_UPLOAD="1",OPENDIVE_PLANNING_API_KEY=os.environ["GEMINI_API_KEY"])
        try:
            code,stdout,diagnostics,approvals=run_objective(args.binary.resolve(strict=True),workspace,cache,request,env)
            target = workspace / "maintenance-copy.txt"
            copied = target.read_text(encoding="utf-8") if target.is_file() else None
            events = [json.loads(line) for line in stdout if line.startswith("{")]
            unchanged = source.read_text(encoding="utf-8") == text
            verified = code==0 and copied==text and unchanged and any(
                e.get("event")=="native_objective_verified" and e.get("verified_actions")==0 for e in events)
            row = {"intent":intent,"verified":verified,"expected":text,"copied":copied,"source_unchanged":unchanged,
                   "elapsed_ms":(monotonic()-start)*1000,"events":events,"approvals":approvals,"diagnostics":diagnostics,"exit":code}
            args.evidence.write_text(json.dumps(row,indent=2)+"\n",encoding="utf-8")
            print("verified Notepad export",verified,flush=True)
            return 0 if verified else 1
        finally:
            if owned_window(source.stem)==handle and GetWindowThreadProcessId(handle)[1]==pid:
                win32gui.PostMessage(handle,0x0010,0,0)


if __name__=="__main__":
    raise SystemExit(main())
