"""Actual scoped app launch and selection fixture verification; no existing app mutation."""
import argparse,ctypes as C,json,pathlib,subprocess,tempfile,time,uuid
from ctypes import wintypes as W
import os

# This harness answers approvals itself. Plain piped input is refused by default.
os.environ.setdefault("OPENDIVE_SUPERVISED_STDIN", "1")
p=argparse.ArgumentParser();p.add_argument("--binary",required=True);p.add_argument("--fixture",required=True);a=p.parse_args()
binary=str(pathlib.Path(a.binary).resolve());fixture=str(pathlib.Path(a.fixture).resolve())
k=C.WinDLL("kernel32",use_last_error=True);u=C.WinDLL("user32",use_last_error=True)
k.OpenProcess.argtypes=[W.DWORD,W.BOOL,W.DWORD];k.OpenProcess.restype=W.HANDLE
k.WaitForSingleObject.argtypes=[W.HANDLE,W.DWORD];k.WaitForSingleObject.restype=W.DWORD
k.CloseHandle.argtypes=[W.HANDLE]
k.CreateEventW.argtypes=[C.c_void_p,W.BOOL,W.BOOL,W.LPCWSTR];k.CreateEventW.restype=W.HANDLE
u.IsWindow.argtypes=[W.HWND];u.IsWindow.restype=W.BOOL
u.GetWindowThreadProcessId.argtypes=[W.HWND,C.POINTER(W.DWORD)]
u.GetDlgItem.argtypes=[W.HWND,C.c_int];u.GetDlgItem.restype=W.HWND
u.SendMessageTimeoutW.argtypes=[W.HWND,W.UINT,C.c_size_t,C.c_ssize_t,W.UINT,W.UINT,C.POINTER(C.c_size_t)]
u.SendMessageTimeoutW.restype=C.c_ssize_t
with tempfile.TemporaryDirectory() as td:
    plan=pathlib.Path(td)/"plan.json"
    def start(steps):
        plan.write_text(json.dumps({"version":1,"steps":steps}),encoding="utf-8")
        return subprocess.Popen([binary,td,"--execute","--trusted-workspace","--desktop","--plan",str(plan)],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.PIPE,text=True,encoding="utf-8")
    def run(steps,answers=None):
        child=start(steps);out,err=child.communicate(answers or "y\n"*len(steps),timeout=30)
        return child.returncode,[v for l in out.splitlines() if (v:=json.loads(l)).get("route")=="desktop"],err
    for app in ("character_map","windows_version"):
        child=start([{"type":"desktop_launch_scoped","app":app},{"type":"desktop_inspect"}])
        h=None
        try:
            child.stdin.write("y\n");child.stdin.flush()
            while True:
                l=child.stdout.readline()
                assert l,child.stderr.read()
                v=json.loads(l)
                if v.get("route")=="desktop":break
            assert v["ok"],v
            obs=v["observation"];w=obs["window"];owner=W.DWORD()
            assert u.IsWindow(w["handle"]) and u.GetWindowThreadProcessId(w["handle"],C.byref(owner)) and owner.value==w["pid"]
            h=k.OpenProcess(0x100000,False,w["pid"]);assert h and k.WaitForSingleObject(h,0)==258
            child.stdin.write("y\n");child.stdin.flush()
            out,err=child.communicate(timeout=20);assert child.returncode==0,err
            ev=[v for l in out.splitlines() if (v:=json.loads(l)).get("route")=="desktop"]
            assert len(ev)==1 and any(x==w for x in ev[0]["observation"]["windows"])
            assert k.WaitForSingleObject(h,5000)==0,"scoped app not terminated"
            print("G2_REAL_APP_LAUNCH",json.dumps({"app":app,"verified":True,"ready_us":obs["ready_us"],"dispatch_us":obs["dispatch_us"],"cleanup":True}),flush=True)
        finally:
            if child.poll() is None:child.kill();child.wait(timeout=5)
            if h:k.CloseHandle(h)
    code,ev,err=run([{"type":"desktop_launch_scoped","app":"character_map"}],"n\n")
    assert code!=0 and not ev
    eventname="Local\\OpenDiveSelect-"+uuid.uuid4().hex
    event=k.CreateEventW(None,False,False,eventname);assert event
    child=subprocess.Popen([fixture,"--fixture",eventname])
    try:
        root=None
        for _ in range(20):
            code,ev,err=run([{"type":"desktop_inspect"}]);assert code==0,err
            m=[x for x in ev[0]["observation"]["windows"] if x["pid"]==child.pid]
            if len(m)==1:root=m[0];break
            time.sleep(.1)
        assert root
        observe={"type":"desktop_uia_observe","window":root}
        code,ev,err=run([observe]);assert code==0,err
        controls=ev[0]["observation"]["controls"]
        matches=[x for x in controls if x["target"]["name"]=="Beta" and x["select"]]
        assert len(matches)==1,[(x["target"]["name"],x["target"]["role"],x["select"]) for x in controls]
        action={"type":"desktop_uia_select","target":matches[0]["target"]}
        def index():
            n=C.c_size_t();h=u.GetDlgItem(root["handle"],107)
            assert h and u.SendMessageTimeoutW(h,0x188,0,0,3,1000,C.byref(n))
            return n.value
        assert index()==0
        code,ev,err=run([action,observe]);assert code==0,err
        assert index()==1 and ev[0]["ok"]
        print("G2_SELECTION",json.dumps({"verified":True,"dispatch_us":ev[0]["observation"]["dispatch_us"],"independent_index":1}),flush=True)
        code,_,_=run([action]);assert code!=0 and index()==1
        print("G2_SELECTION_DENIAL stale_selected=true unchanged=true",flush=True)
    finally:
        if child.poll() is None:child.terminate();child.wait(timeout=5)
        k.CloseHandle(event)
