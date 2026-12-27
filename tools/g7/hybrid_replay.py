"""Train and replay through the production verifier on two owned window layouts."""
import argparse
import csv
import ctypes
from ctypes import wintypes
import json
import os
from pathlib import Path
import queue
import subprocess
import sys
import tempfile
import threading
import time


def run(binary, request, document, workspace, cache):
    document.write_text(json.dumps(request), encoding="utf-8")
    env = {k:v for k,v in os.environ.items() if k.upper() not in
           {"OPENDIVE_OPERATOR_PROTOCOL","OPENDIVE_OPERATOR_CANCEL_EVENT","GEMINI_API_KEY",
            "GOOGLE_API_KEY","OPENAI_API_KEY","OPENDIVE_API_KEY"}}
    start = time.perf_counter()
    process = subprocess.Popen([str(binary), "adaptive", "--workflow", str(workspace), str(cache),
                                str(document)], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                               stderr=subprocess.STDOUT, text=True, encoding="utf-8", env=env,
                               creationflags=subprocess.CREATE_NO_WINDOW)
    events = queue.Queue()

    def collect():
        for line in process.stdout:
            events.put(line)
        events.put(None)

    thread = threading.Thread(target=collect, daemon=True)
    thread.start()
    lines = []
    try:
        process.stdin.write("y\n" * 24)
        process.stdin.flush()
        deadline = time.monotonic() + 22
        while time.monotonic() < deadline:
            try:
                line = events.get(timeout=.02)
            except queue.Empty:
                continue
            if line is None:
                break
            lines.append(line)
        else:
            raise TimeoutError("hybrid workflow did not finish")
        status = process.wait(timeout=4)
    finally:
        if process.poll() is None:
            process.terminate()
            process.wait(timeout=4)
        process.stdin.close()
        thread.join(timeout=3)
        process.stdout.close()
    records = [json.loads(line) for line in lines if line.startswith("{")]
    return {"exit":status,"ms":round((time.perf_counter()-start)*1000,3),
            "events":records,"diagnostics":[line.strip() for line in lines if not line.startswith("{")]}


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("binary", type=Path)
    parser.add_argument("fixture",type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--cross-app",action="store_true")
    args = parser.parse_args()
    binary = args.binary.resolve(strict=True)
    user = ctypes.WinDLL("user32")
    user.FindWindowW.argtypes = [wintypes.LPCWSTR,wintypes.LPCWSTR]
    user.FindWindowW.restype = wintypes.HWND
    user.GetWindowThreadProcessId.argtypes = [wintypes.HWND,ctypes.POINTER(wintypes.DWORD)]
    user.GetForegroundWindow.restype = wintypes.HWND
    user.SetForegroundWindow.argtypes = [wintypes.HWND]
    user.SendMessageTimeoutW.argtypes = [wintypes.HWND,wintypes.UINT,ctypes.c_size_t,ctypes.c_ssize_t,
                                        wintypes.UINT,wintypes.UINT,ctypes.POINTER(ctypes.c_size_t)]
    user.SendMessageTimeoutW.restype = ctypes.c_ssize_t
    rows = []
    success = False
    browser_server = outside_server = None
    try:
        with tempfile.TemporaryDirectory(prefix="od-hybrid-") as temp:
            base = Path(temp)
            workspace,cache = base/"workspace",base/"cache"
            workspace.mkdir()
            cache.mkdir()
            if args.cross_app:
                sys.path.insert(0,str(Path(__file__).resolve().parents[1]))
                import g3_workflows as web
                web.SELECTORS="dom"
                original=web.page
                web.page=lambda app,token:original(app,token).replace(
                    'get("option").addEventListener',
                    'get("editor").addEventListener("input",e=>report("filled",e.target.value));get("option").addEventListener',1)
                outside_server,web.outside_url=web.launch(True)
                browser_server,origin=web.launch()
                payload="Calibration record 7B"
                (workspace/"calibration.txt").write_text(payload,encoding="utf-8")
                sid=next(csv.reader(subprocess.check_output(
                    ["whoami.exe","/user","/fo","csv","/nh"],text=True).splitlines()))[1].strip()
                for path,access in ((base,"RX"),(workspace,"(OI)(CI)RX")):
                    subprocess.run(["icacls.exe",str(path),"/grant",f"*{sid}:{access}"],
                                   check=True,capture_output=True)
            for name,moved,learn,required,anchor,duplicate in (
                    ("train",False,True,False,"North lane",False),
                    ("replay",True,False,True,"South lane",False),
                    ("ambiguous",True,True,False,None,True)):
                target = "Publish" if moved else "Inspect"
                witness = "Transfer recorded" if moved else "Review recorded"
                cls,title = "ODProceduralFixture","UEP procedural test"
                if user.FindWindowW(cls,title):
                    raise RuntimeError("another fixture is open")
                fixture=subprocess.Popen([str(args.fixture.resolve(strict=True)),"17","hybrid",
                                          "moved" if moved else "initial"])
                try:
                    hwnd=0
                    for _ in range(60):
                        hwnd=user.FindWindowW(cls,title)
                        pid=wintypes.DWORD()
                        if hwnd and user.GetWindowThreadProcessId(hwnd,ctypes.byref(pid)) and pid.value==fixture.pid:
                            user.SetForegroundWindow(hwnd)
                            if user.GetForegroundWindow()==hwnd:
                                break
                        time.sleep(.05)
                    else:
                        raise RuntimeError("owned fixture could not take foreground")
                    node={"kind":"visual_click","provider":"hybrid","query":target,
                          "witness":witness,"require_skill":required}
                    if anchor:
                        node["row_label"]=anchor
                    request={"intent":"Process the indicated calibration row","learn":learn,
                             "desktop":{"label":"Owned calibration console",
                                        "window":{"pid":fixture.pid,"name":title,"class":cls}},
                             "graph":[{"id":"process","step":node}]}
                    browser_used=args.cross_app and name=="replay"
                    if browser_used:
                        app=web.APPS[0]
                        token="hybrid-cross-app-owned"
                        web.records[token]={"app":app,"events":[],"navigations":0,"state_reads":0}
                        url=f"{origin}/app/{app[0]}?token={token}"
                        request.update(filesystem={"label":"Owned workspace"},
                            browser={"label":"Owned form","origin":origin,"url":url,
                                     "expected_title":app[1],"python":sys.executable},
                            graph=[{"id":"open","step":{"kind":"browser","action":{"type":"navigate",
                                                                       "url":url,"expected_title":app[1]}}},
                                   {"id":"fill","depends_on":["open"],"step":{"kind":"file_to_browser",
                                     "source":"calibration.txt","selector":"dom_id:editor"}},
                                   {"id":"process","depends_on":["fill"],"step":node}])
                    result=run(binary,request,base/"request.json",workspace,cache)
                    if browser_used:
                        result.update(browser_events=web.records[token]["events"],
                                      outside_requests=len(web.outside_requests),
                                      source_unchanged=(workspace/"calibration.txt").read_text(encoding="utf-8")==payload)
                    count=ctypes.c_size_t()
                    assert user.SendMessageTimeoutW(hwnd,0x8000+90,0,0,3,1000,ctypes.byref(count))
                    result.update(case=name,observed_click_count=count.value//10,
                                  observed_row=count.value%10,retained_pixels=0)
                    rows.append(result)
                    print(name,result["exit"],count.value,flush=True)
                finally:
                    fixture.terminate()
                    fixture.wait(timeout=5)
                if duplicate:
                    assert result["exit"]!=0 and result["observed_click_count"]==0,result
                else:
                    assert result["exit"]==0 and result["observed_click_count"]==1 and result["observed_row"]==1+int(moved),result
                    [verified]=[e for e in result["events"] if e.get("event")=="visual_workflow_verified"]
                    assert verified["result"]["visible_witness_verified"] and verified["model_calls"]==0
                    if browser_used:
                        assert result["browser_events"]==[["filled",payload]] and not result["outside_requests"],result
                        assert result["source_unchanged"],result
                        assert [e["node"] for e in result["events"] if e.get("event")=="graph_node_verified"]==[
                            "open","fill","process"]
                    if learn:
                        assert verified["learned"],verified
                    else:
                        assert any(e.get("event")=="visual_skill_resolved" and e.get("handle") for e in result["events"])
            success=True
    finally:
        for server in (browser_server,outside_server):
            if server:
                server.shutdown()
                server.server_close()
        with args.output.open("x",encoding="utf-8",newline="\n") as out:
            json.dump({"success":success,"qualification":False,"rows":rows},out,indent=2)
            out.write("\n")


if __name__=="__main__":
    main()
