"""Fixed Notepad goals on disposable classic Windows CI.
Each task opens a new supervised instance, checks exact state via Win32
WM_GETTEXT, and verifies process termination. Unsupported tasks remain failures.
"""
import argparse,ctypes as C,json,math,os,pathlib,queue,subprocess,threading,time
from ctypes import wintypes as W

# This harness answers approvals itself. Plain piped input is refused by default.
os.environ.setdefault("OPENDIVE_SUPERVISED_STDIN", "1")
assert os.environ.get("GITHUB_ACTIONS")=="true" and os.environ.get("OPENDIVE_DISPOSABLE_WINDOWS_G2")=="1"
p=argparse.ArgumentParser();p.add_argument("--binary",required=True);p.add_argument("--repetitions",type=int,default=5);a=p.parse_args()
assert 1<=a.repetitions<=5
binary=str(pathlib.Path(a.binary).resolve())
CASES={
 "insert_document":["OpenDive draft"],
 "append_paragraph":["First paragraph","First paragraph\r\nSecond paragraph"],
 "replace_middle_line":["First\r\nIncorrect\r\nLast","First\r\nCorrected\r\nLast"],
 "delete_last_line":["Keep this\r\nRemove this","Keep this"],
 "unicode_document":["English","Unicode: \u03a9 \u4e16\u754c"],
 "clear_document":["Disposable draft",""],
}
k=C.WinDLL("kernel32",use_last_error=True);u=C.WinDLL("user32",use_last_error=True)
k.OpenProcess.argtypes=[W.DWORD,W.BOOL,W.DWORD];k.OpenProcess.restype=W.HANDLE
k.WaitForSingleObject.argtypes=[W.HANDLE,W.DWORD];k.WaitForSingleObject.restype=W.DWORD
k.CloseHandle.argtypes=[W.HANDLE]
u.GetWindowThreadProcessId.argtypes=[W.HWND,C.POINTER(W.DWORD)]
u.SendMessageTimeoutW.argtypes=[W.HWND,W.UINT,C.c_size_t,C.c_ssize_t,W.UINT,W.UINT,C.POINTER(C.c_size_t)]
u.SendMessageTimeoutW.restype=C.c_ssize_t
def read(target):
    h=target["handle"];pid=W.DWORD()
    assert u.GetWindowThreadProcessId(h,C.byref(pid)) and pid.value==target["root"]["pid"],"oracle process identity"
    buf=C.create_unicode_buffer(2050);n=C.c_size_t()
    assert u.SendMessageTimeoutW(h,13,len(buf),C.addressof(buf),3,1000,C.byref(n)) and n.value<=2048
    return buf.value
class Session:
    def __enter__(self):
        self.p=subprocess.Popen([binary,"desktop-session","--execute","--trusted-desktop-session"],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.DEVNULL,text=True,encoding="utf-8")
        self.q=queue.Queue()
        def pump():
            for l in self.p.stdout:self.q.put(l)
            self.q.put(None)
        threading.Thread(target=pump,daemon=True).start()
        assert self.read()["ready"];self.pid=None;self.seq=0;return self
    def read(self):
        l=self.q.get(timeout=20);assert l is not None,"session ended";return json.loads(l)
    def act(self,a):
        self.p.stdin.write(json.dumps(a)+"\n");self.p.stdin.flush();v=self.read();assert v["approval_required"] and v["action"]==a,v
        self.p.stdin.write("y\n");self.p.stdin.flush();v=self.read();assert v["ok"],v
        o=v["observation"];self.seq+=1
        if self.pid is None:self.pid=o["worker_pid"]
        assert o["worker_pid"]==self.pid and o["session_action_index"]==self.seq
        return o
    def __exit__(self,*_):
        self.p.stdin.close()
        try:self.p.wait(timeout=10)
        except subprocess.TimeoutExpired:self.p.kill();self.p.wait(timeout=5);raise
def run_goal(case,values,rep):
    h=None;times=[];row={"case":case,"rep":rep,"verified":False,"dispatch_us":times}
    try:
        with Session() as s:
            w=s.act({"type":"desktop_launch_scoped","app":"notepad"})["window"]
            h=k.OpenProcess(0x100000,False,w["pid"]);assert h and k.WaitForSingleObject(h,0)==258
            observe={"type":"desktop_edit_controls","window":w}
            cs=s.act(observe)["controls"]
            candidates=[v for v in cs if v["target"]["multiline"]]
            assert len(candidates)==1,"no unique classic Notepad document edit"
            t=candidates[0]["target"];assert read(t)==candidates[0]["value"]=="","new document not empty"
            for value in values:
                before=read(t)
                v=s.act({"type":"desktop_set_text","target":t,"expected":before,"value":value})
                times.append(v["dispatch_us"]);assert read(t)==value,"native document oracle mismatch"
        row["verified"]=True
    except Exception as exc:
        row["error"]=repr(exc)
    finally:
        if h:
            cleanup=k.WaitForSingleObject(h,5000)==0;k.CloseHandle(h)
            row["owned_process_cleanup"]=cleanup
            if not cleanup:row["verified"]=False;row["cleanup_error"]="owned process did not exit within 5 seconds"
    return row
rows=[];cleanup_failed=False
for rep in range(a.repetitions):
    for case,values in CASES.items():
        if cleanup_failed:row={"case":case,"rep":rep,"verified":False,"error":"prior owned-process cleanup unverified; no further activation"}
        else:
            try:row=run_goal(case,values,rep)
            except Exception as exc:row={"case":case,"rep":rep,"verified":False,"error":repr(exc)}
            cleanup_failed=row.get("owned_process_cleanup") is False
        rows.append(row);print("G2_NOTEPAD_TRIAL",json.dumps(row),flush=True)
# Report launch capability separately from actual goals, without calling a
# delegated launcher success. Only disposable runner may execute these probes.
for app in ("calculator","paint"):
    try:
        with Session() as s:
            v=s.act({"type":"desktop_launch_scoped","app":app})
            print("G2_LEGACY_LAUNCH_PROBE",json.dumps({"app":app,"verified":True,"window_class":v["window"]["class"],"ready_us":v["ready_us"]}),flush=True)
    except Exception as exc:
        print("G2_LEGACY_LAUNCH_PROBE",json.dumps({"app":app,"verified":False,"error":repr(exc)}),flush=True)
v=sorted(x for r in rows if r["verified"] for x in r["dispatch_us"])
result={"planned":len(CASES)*a.repetitions,"attempted":len(rows),"verified":sum(r["verified"] for r in rows),"distinct_verified":len({r["case"] for r in rows if r["verified"]}),"dispatch_p95_us":v[math.ceil(len(v)*.95)-1] if v else None}
print("G2_NOTEPAD_RESULT",json.dumps(result),flush=True)
assert result["verified"]==result["planned"]
