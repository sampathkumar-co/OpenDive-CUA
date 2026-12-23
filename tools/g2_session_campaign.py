"""Production desktop-session verification against real Windows applications
and a separate selection fixture. No existing app instance is reused.
Keep all attempted rows, no replay after failure."""
import argparse,ctypes as C,json,math,pathlib,queue,subprocess,threading,time,uuid
from ctypes import wintypes as W
import os

# This harness answers approvals itself. Plain piped input is refused by default.
os.environ.setdefault("OPENDIVE_SUPERVISED_STDIN", "1")
p=argparse.ArgumentParser()
p.add_argument("--binary",required=True);p.add_argument("--fixture",required=True)
p.add_argument("--real-repetitions",type=int,default=5)
p.add_argument("--selection-repetitions",type=int,default=5)
a=p.parse_args();assert 1<=a.real_repetitions<=5 and 1<=a.selection_repetitions<=5
binary=str(pathlib.Path(a.binary).resolve());fixture=str(pathlib.Path(a.fixture).resolve())
k=C.WinDLL("kernel32",use_last_error=True);u=C.WinDLL("user32",use_last_error=True)
k.OpenProcess.argtypes=[W.DWORD,W.BOOL,W.DWORD];k.OpenProcess.restype=W.HANDLE
k.WaitForSingleObject.argtypes=[W.HANDLE,W.DWORD];k.WaitForSingleObject.restype=W.DWORD
k.CloseHandle.argtypes=[W.HANDLE]
k.CreateEventW.argtypes=[C.c_void_p,W.BOOL,W.BOOL,W.LPCWSTR];k.CreateEventW.restype=W.HANDLE
u.GetWindowThreadProcessId.argtypes=[W.HWND,C.POINTER(W.DWORD)]
u.GetDlgItem.argtypes=[W.HWND,C.c_int];u.GetDlgItem.restype=W.HWND
u.SendMessageTimeoutW.argtypes=[W.HWND,W.UINT,C.c_size_t,C.c_ssize_t,W.UINT,W.UINT,C.POINTER(C.c_size_t)];u.SendMessageTimeoutW.restype=C.c_ssize_t
def send(hwnd,msg,w=0,l=0):
    n=C.c_size_t();assert hwnd,("missing native oracle HWND",msg)
    assert u.SendMessageTimeoutW(hwnd,msg,w,l,3,1000,C.byref(n)),("native oracle message failed",msg,C.get_last_error())
    return n.value
def text(root,id):
    buf=C.create_unicode_buffer(2050);n=send(u.GetDlgItem(root,id),13,len(buf),C.addressof(buf))
    assert n<=2048;return buf.value
def check_owner(w):
    pid=W.DWORD();assert u.GetWindowThreadProcessId(w["handle"],C.byref(pid)) and pid.value==w["pid"]
def lookup(cs,id):
    matches=[x for x in cs if x["target"]["automation_id"]==str(id)]
    assert len(matches)==1,("control identity",id,len(matches));return matches[0]
class Session:
    def __enter__(self):
        self.p=subprocess.Popen([binary,"desktop-session","--execute","--trusted-desktop-session"],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.DEVNULL,text=True,encoding="utf-8")
        self.q=queue.Queue()
        def pump():
            for line in self.p.stdout:self.q.put(line)
            self.q.put(None)
        threading.Thread(target=pump,daemon=True).start()
        self.pid=None;self.sequence=0
        assert self.read()["ready"]
        return self
    def read(self):
        line=self.q.get(timeout=20);assert line is not None,"session ended"
        return json.loads(line)
    def action(self,action,yes=True):
        self.p.stdin.write(json.dumps(action)+"\n");self.p.stdin.flush()
        approve=self.read();assert approve["approval_required"] and approve["action"]==action
        self.p.stdin.write("y\n" if yes else "n\n");self.p.stdin.flush()
        if not yes:
            assert self.p.wait(timeout=10)!=0;return None
        event=self.read();assert event["ok"],event
        v=event["observation"];self.sequence+=1
        if self.pid is None:self.pid=v["worker_pid"]
        assert v["worker_pid"]==self.pid and v["session_action_index"]==self.sequence
        v["broker_us"]=event["micros"]
        return v
    def __exit__(self,*_):
        self.p.stdin.close()
        try:self.p.wait(timeout=10)
        except subprocess.TimeoutExpired:self.p.kill();self.p.wait(timeout=5);raise
rows=[]
def record(scope,case,rep,v,ok=True):
    row={"scope":scope,"case":case,"rep":rep,"verified":ok}
    for key in ("dispatch_us","prepare_us","verify_us","broker_us","ready_us"):
        if key in v:row[key]=v[key]
    rows.append(row);print("G2_SESSION_TRIAL",json.dumps(row),flush=True)
def real(rep):
    h=None
    try:
        with Session() as s:
            v=s.action({"type":"desktop_launch_scoped","app":"character_map"});w=v["window"];check_owner(w)
            h=k.OpenProcess(0x100000,False,w["pid"]);assert h and k.WaitForSingleObject(h,0)==258
            record("real","charmap_launch",rep,v)
            def observe():return s.action({"type":"desktop_uia_observe","window":w})
            cs=observe()["controls"];c=lookup(cs,104)
            original=text(w["handle"],104);assert c["value"]==original+"\r"
            for case,value in [("replace_copy_buffer","OpenDive disposable text"),("clear_copy_buffer","")]:
                target=lookup(cs,104)
                v=s.action({"type":"desktop_uia_set_value","target":target["target"],"expected":target["value"],"value":value,"expected_after":value+"\r"})
                assert text(w["handle"],104)==value
                record("real",case,rep,v)
                cs=observe()["controls"]
            # The selected glyph is independently read from the native label.
            # Exercise app-specific Select only for the deterministic default
            # exclamation-mark character; other locale/font defaults fail.
            # Different Windows releases expose the selected glyph label
            # through different controls. Derive the explicit approved value
            # from the live read-only UIA label; independently verify the
            # actual native edit buffer after dispatch. No guessing glyphs.
            import re
            labels=[re.match(r"^U\+([0-9A-Fa-f]{4,6}):",x["target"]["name"]) for x in cs if x["target"]["role"]==50020]
            codes={int(m.group(1),16) for m in labels if m}
            assert len(codes)==1,("selected glyph label unavailable or ambiguous",sorted(codes))
            glyph=chr(codes.pop());assert glyph.isprintable() and not glyph.isspace(),"unsupported default glyph"
            target=lookup(cs,103);witness=lookup(cs,104)
            assert text(w["handle"],104)==""
            v=s.action({"type":"desktop_uia_invoke","target":target["target"],"witness":witness["target"],"expected":"\r","value":glyph+"\r"})
            assert text(w["handle"],104)==glyph
            record("real","append_selected_glyph",rep,v)
        assert k.WaitForSingleObject(h,5000)==0,"charmap survived session"
    finally:
        if h:k.CloseHandle(h)
    h=None
    try:
        with Session() as s:
            v=s.action({"type":"desktop_launch_scoped","app":"windows_version"});w=v["window"];check_owner(w)
            h=k.OpenProcess(0x100000,False,w["pid"]);assert h and k.WaitForSingleObject(h,0)==258
            record("real","winver_launch",rep,v)
            v=s.action({"type":"desktop_inspect"})
            assert w in v["windows"];record("real","winver_rediscover",rep,v)
        assert k.WaitForSingleObject(h,5000)==0,"winver survived session"
    finally:
        if h:k.CloseHandle(h)
def select_campaign(rep):
    name="Local\\OpenDiveSelectionSession-"+uuid.uuid4().hex
    event=k.CreateEventW(None,False,False,name);assert event
    child=subprocess.Popen([fixture,"--fixture",name],stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
    try:
        time.sleep(.3)
        with Session() as s:
            v=s.action({"type":"desktop_inspect"})
            ws=[w for w in v["windows"] if w["pid"]==child.pid];assert len(ws)==1
            root=ws[0];hwnd=u.GetDlgItem(root["handle"],107);assert hwnd
            observe={"type":"desktop_uia_observe","window":root}
            cs=s.action(observe)["controls"]
            for i in range(12):
                target_index=1-i%2;label="Beta" if target_index else "Alpha"
                target=[x for x in cs if x["target"]["name"]==label and x["select"]]
                assert len(target)==1 and target[0]["value"]=="0"
                assert send(hwnd,0x188)==1-target_index
                v=s.action({"type":"desktop_uia_select","target":target[0]["target"]})
                assert send(hwnd,0x188)==target_index
                record("fixture","select_"+label,rep*12+i,v)
                cs=s.action(observe)["controls"]
    finally:
        if child.poll() is None:child.terminate();child.wait(timeout=5)
        k.CloseHandle(event)
failure=None
try:
    for rep in range(a.real_repetitions):real(rep)
    for rep in range(a.selection_repetitions):select_campaign(rep)
except Exception as exc:
    failure=repr(exc)
    print("G2_SESSION_FAILURE",json.dumps({"verified_before_failure":len(rows),"error":failure}),flush=True)
    raise
finally:
    for scope in ("real","fixture"):
        subset=[r for r in rows if r["scope"]==scope];stats={}
        for metric in ("dispatch_us","prepare_us","verify_us","broker_us"):
            v=sorted(r[metric] for r in subset if metric in r)
            stats[metric+"_p95"]=v[math.ceil(len(v)*.95)-1] if v else None
        print("G2_SESSION_RESULT",json.dumps({"scope":scope,"verified":len(subset),"planned":a.real_repetitions*6 if scope=="real" else a.selection_repetitions*12,"failure":failure,"distinct_goals":len(set(r["case"] for r in subset)),"metrics":stats,"qualification":False}),flush=True)
