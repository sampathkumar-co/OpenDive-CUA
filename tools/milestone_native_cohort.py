"""Exercise the Windows objective broker with a real authorized gateway and owned UI."""
import argparse
import base64
from http.server import ThreadingHTTPServer
import json
import os
from pathlib import Path
import secrets
import subprocess
import sys
import tempfile
from threading import Thread
from time import perf_counter, sleep

import win32gui
from win32process import GetWindowThreadProcessId

from autonomous_objective_cohort import ENDPOINT, Fixture, MODEL

# This harness answers approvals itself. Plain piped input is refused by default.
os.environ.setdefault("OPENDIVE_SUPERVISED_STDIN", "1")


def run(binary,fixture,python,server,case,folder,legacy):
    root=folder/case["id"]
    root.mkdir()
    workspace=root/"workspace"
    workspace.mkdir()
    cache=root/"cache"
    cache.mkdir()
    for filename,text in case.get("files",{}).items():
        (workspace/filename).write_text(text,encoding="utf-8")
    name="Objective owned fixture "+secrets.token_hex(5)
    snapshot=root/"witness.txt"
    child=subprocess.Popen([str(fixture),name,str(snapshot),*case["labels"],case.get("mode","normal")])
    try:
        for _ in range(80):
            hwnd=win32gui.FindWindow(None,name)
            if hwnd and GetWindowThreadProcessId(hwnd)[1]==child.pid and snapshot.exists():
                break
            sleep(.05)
        else:
            raise RuntimeError("owned fixture did not become ready")
        request={"mode":"route" if legacy else "goal","intent":case["intent"],"desktop":{"label":"Owned Windows intake",
                 "window":{"pid":child.pid,"name":name,"class":win32gui.GetClassName(hwnd)}}}
        if "browser" in case:
            token=secrets.token_hex(8)
            name,value=case["browser"]
            server.cases[token]={"observed":[],"fields":[{"kind":"text","label":name,"id":"text","value":value}]}
            origin=f"http://127.0.0.1:{server.server_port}"
            request["browser"]={"label":"Owned browser source","origin":origin,"url":f"{origin}/work?run={token}",
                                "expected_title":"Evaluation workspace","python":str(python)}
        env={key:value for key,value in os.environ.items()
             if not key.endswith("_API_KEY") and not key.startswith("OPENDIVE_OPERATOR_")}
        env.update(OPENDIVE_PLANNING_ENDPOINT=ENDPOINT,OPENDIVE_MODEL=MODEL,
                   OPENDIVE_OBJECTIVE_CALL_LIMIT="2",OPENDIVE_BLOCK_VISUAL_UPLOAD="1",
                   OPENDIVE_PLANNING_API_KEY=os.environ["GEMINI_API_KEY"])
        start=perf_counter()
        result=subprocess.run([str(binary),"adaptive","--operator-objective",
                               str(workspace),str(cache),"--cloud"],input=json.dumps(request)+"\n"+"y\n"*30,
                              capture_output=True,encoding="utf-8",errors="replace",env=env,timeout=60)
        elapsed=(perf_counter()-start)*1000
        assert child.poll() is None and GetWindowThreadProcessId(hwnd)[1]==child.pid
        left,right,ready=snapshot.read_text(encoding="utf-8-sig").splitlines()
        observed=[base64.b64decode(value).decode("utf-8") for value in (left,right)]+[ready]
        events=[json.loads(line) for line in result.stdout.splitlines() if line.startswith("{")]
        marker="adaptive_desktop_completed" if legacy else "native_objective_verified"
        done=next((event for event in events if event.get("event")==marker),None)
        positive=case.get("positive",True)
        oracle=observed==case["expected"]
        status=next((code for code in (401,403,429,500,503) if f"planning endpoint returned HTTP {code}" in result.stderr),None)
        usage=[e for e in events if e.get("event")=="planning_model_response"]
        return dict(case=case["id"],intent=case["intent"],positive=positive,
                    verified_success=bool(done and result.returncode==0 and oracle and positive),
                    correct_stop=not positive and not done and result.returncode!=0 and oracle and status is None,
                    false_completion=bool(done and (not positive or not oracle)),
                    unexpected_state=not oracle,expected=case["expected"],observed=observed,
                    host_ms=round(elapsed,3),approval_us=done.get("approval_us") if done else None,
                    first_verified_us=done.get("first_useful_verified_us") if done else None,
                    model_calls=sum(e.get("event")=="model_call_attempt" for e in events),
                    reported_tokens=sum(e.get("total_tokens") or 0 for e in usage),
                    provider_http=status,legacy=legacy,events=events,diagnostics=result.stderr)
    finally:
        if child.poll() is None:
            child.terminate()
            child.wait(timeout=5)


def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("binary",type=Path)
    p.add_argument("fixture",type=Path)
    p.add_argument("cases",type=Path)
    p.add_argument("output",type=Path)
    p.add_argument("--python",type=Path,required=True)
    p.add_argument("--case",action="append")
    p.add_argument("--legacy",action="store_true")
    a=p.parse_args()
    cases=[case for case in json.loads(a.cases.read_text(encoding="utf-8-sig"))
           if not a.case or case["id"] in a.case]
    assert cases
    browser_python=a.python.resolve(strict=True)
    if any("browser" in case for case in cases):
        subprocess.run([str(browser_python),"-I","-c","import playwright.sync_api"],check=True,timeout=10)
    server=ThreadingHTTPServer(("127.0.0.1",0),Fixture)
    server.cases={}
    Thread(target=server.serve_forever,daemon=True).start()
    try:
        with tempfile.TemporaryDirectory(prefix="opendive-unified-") as temp:
            with a.output.open("x",encoding="utf-8",newline="\n") as stream:
                for i,case in enumerate(cases):
                    row=run(a.binary.resolve(strict=True),a.fixture.resolve(strict=True),
                            browser_python,server,case,Path(temp),a.legacy)
                    stream.write(json.dumps(row)+"\n")
                    stream.flush()
                    print(row["case"],row["verified_success"],row["correct_stop"],row["model_calls"],
                          row["reported_tokens"],row["provider_http"],row["host_ms"],flush=True)
                    if row["provider_http"] in (401,403,429):
                        raise SystemExit(f"Provider stopped the cohort with HTTP {row['provider_http']}")
                    if i+1<len(cases):
                        sleep(15 if row["provider_http"] else 7.5)
    finally:
        server.shutdown()
        server.server_close()


if __name__=="__main__":
    main()
