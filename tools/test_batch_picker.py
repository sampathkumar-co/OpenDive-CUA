"""Local-only application check using an owned Windows shell file dialog."""
import ctypes as c
import http.server, json, os, pathlib, subprocess, sys, tempfile, threading, time
import win32gui
from test_routed_batch import Page

src=pathlib.Path(__file__).resolve().parents[1]/"research"/"g2-holdout-v1"
sys.path.insert(0,str(src))
from owned import OwnedTree,candidates
from replay_session import eligible

def check(tree,origin,visual):
    def roots():return candidates(tree,eligible)
    time.sleep(1.6)
    windows=roots()
    assert len(windows)==1
    root=windows[0]
    pid=root["pid"]
    assert tree.owns(pid)
    k=c.windll.kernel32
    k.OpenProcess.restype=c.c_void_p
    h=c.c_void_p(k.OpenProcess(0x1000,False,pid))
    assert h.value
    try:
        times=[c.c_uint64() for _ in range(4)]
        assert k.GetProcessTimes(h,*[c.byref(v) for v in times])
    finally:k.CloseHandle(h)
    scope=dict(window=root,process_created=times[0].value,path=[],parent_runtime=[],offset=0,limit=16)
    task=dict(app="shell_picker",name="Invoices",role=50007,op="select")
    def oracle(selected):
        assert roots()==[root] and tree.owns(pid)
        result=subprocess.check_output([sys.executable,"-B",str(src/"recovery_oracle.py"),
                      json.dumps([root["handle"],pid,task])],text=True,timeout=15)
        nodes=json.loads(result)
        assert len(nodes)==1 and nodes[0]["selected"] is selected
    oracle(False)
    if visual and win32gui.GetForegroundWindow()!=root["handle"]:win32gui.SetForegroundWindow(root["handle"])
    step=dict(kind="desktop",goal=dict(scope=scope,query=dict(capability="select",role_hint=50007,name=task["name"]),
              desired=dict(kind="select")),when=dict(probe=2,equals=True))
    if visual:step.update(phrase=task["name"],require_visual=True)
    batch=dict(steps=[dict(kind="browser",action=dict(type="navigate",url=origin+"/",expected_title="Local test")),
        dict(kind="browser",action=dict(type="probe_text",id="dom_id:state",expected="ready")),step,
        dict(kind="browser",action=dict(type="finish"))])
    cmd=[sys.argv[1],"browser","--session","--execute","--trusted-local-browser","--trusted-desktop-batch",
         "--origin",origin,"--python",sys.executable]
    with subprocess.Popen(cmd,stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.PIPE,text=True) as p:
        events=[]
        visual_action=None
        try:
            for line in p.stdout:
                event=json.loads(line)
                events.append(event)
                if event.get("ready"):p.stdin.write(json.dumps(batch)+"\n")
                elif event.get("approval_required"):
                    a=event["action"]
                    kind=a["type"]
                    if kind.startswith("desktop"):
                        assert tree.owns(pid) and roots()==[root]
                        if kind=="desktop_uia_search":assert a["request"]["root"]==scope
                        elif kind=="desktop_scoped_selection_observe":assert a["scope"]==scope
                        elif kind=="desktop_visual_ground":
                            visual_action=a
                            assert visual and a["request"]["window"]==root and a["request"]["process_created"]==times[0].value
                        else:
                            assert kind in ("desktop_uia_select","desktop_legacy_select","desktop_uia_transition")
                            target=a["target"]
                            assert target["root"]==root and target["process_created"]==times[0].value
                            assert target["name"]==task["name"] and target["role"]==task["role"]
                            if kind=="desktop_uia_transition":assert a["change"]["pattern"]=="select_item"
                            oracle(False)
                    else:assert a in [s.get("action") for s in batch["steps"]]
                    p.stdin.write("y\n")
                elif event.get("step_verified"):print(event,flush=True)
                p.stdin.flush()
            rc=p.wait(timeout=5)
            if rc and visual_action and not any(e.get("action",{}).get("type") in
                    ("desktop_uia_transition","desktop_uia_select","desktop_legacy_select") for e in events):
                # Separate read-only diagnostic on the exact observed target.
                oracle(False)
                assert tree.owns(pid) and roots()==[root]
                diag=subprocess.run([sys.argv[1],"desktop-session","--execute","--trusted-desktop-session"],
                    input=json.dumps(visual_action)+"\ny\n",capture_output=True,text=True,timeout=25)
                for line in diag.stdout.splitlines():
                    e=json.loads(line)
                    if "observation" in e:
                        print("Diagnostic",{k:e["observation"].get(k) for k in
                            ("status","native_hit_verified","whole_frame_examined","candidates","source","ocr_scale")},flush=True)
            assert rc==0,p.stderr.read()
            assert events[-1]["batch_done"] and any(e.get("route")==("G2+G4" if visual else "G2") for e in events)
            oracle(True)
            print("Independent file picker selection verified",visual,flush=True)
        finally:
            if p.poll() is None:p.terminate()

from contextlib import contextmanager

# This harness answers approvals itself. Plain piped input is refused by default.
os.environ.setdefault("OPENDIVE_SUPERVISED_STDIN", "1")
@contextmanager
def disposable():
    folder=pathlib.Path(tempfile.mkdtemp(prefix="opendive-picker-"))
    try:yield folder
    finally:
        for i in range(41):
            try:
                if folder.is_symlink() or folder.is_junction():raise RuntimeError("unexpected redirect")
                for item in folder.iterdir():
                    if item.name not in ("Minutes","Invoices") or item.is_symlink() or item.is_junction():
                        raise RuntimeError("unexpected disposable contents")
                    item.rmdir()
                folder.rmdir()
                print("Folder cleanup verified",i,flush=True)
                break
            except OSError as e:
                if e.winerror not in (5,32,33,145) or i==40:raise
                time.sleep(.25)

if __name__=="__main__":
    if not __debug__ or os.environ.get("OPENDIVE_PHYSICAL_VALIDATION")!="1" or c.windll.shell32.IsUserAnAdmin():
        raise SystemExit("requires explicit non-admin validation and assertions")
    with http.server.ThreadingHTTPServer(("127.0.0.1",0),Page) as server:
        thread=threading.Thread(target=server.serve_forever)
        thread.start()
        try:
            for visual in (False,True):
                with disposable() as tmp:
                    for name in ("Minutes","Invoices"):(pathlib.Path(tmp)/name).mkdir()
                    tree=OwnedTree(sys.executable,["-c",'import sys,win32gui;win32gui.GetOpenFileNameW(InitialDir=sys.argv[1],Flags=0x02080808,Title="Review files")',tmp])
                    try:check(tree,f"http://127.0.0.1:{server.server_port}",visual)
                    finally:
                        clean=tree.close()
                        assert clean
                        print("Owned process cleanup verified",flush=True)
        finally:
            server.shutdown()
            thread.join()
