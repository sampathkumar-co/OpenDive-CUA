"""Production Rust desktop path against the disposable native fixture.

Five text cases, 30 repetitions; not 30 distinct real application tasks.
Independent Win32 text oracle; fail-stop, no automated replay.
"""
import argparse,ctypes as C,json,math,pathlib,subprocess,tempfile,time,uuid
from ctypes import wintypes as W
import os

# This harness answers approvals itself. Plain piped input is refused by default.
os.environ.setdefault("OPENDIVE_SUPERVISED_STDIN", "1")

def main():
    p=argparse.ArgumentParser()
    p.add_argument("--binary",required=True)
    p.add_argument("--fixture",required=True)
    p.add_argument("--repetitions",type=int,default=30)
    a=p.parse_args()
    assert 1<=a.repetitions<=30
    binary=str(pathlib.Path(a.binary).resolve())
    fixture=str(pathlib.Path(a.fixture).resolve())
    k=C.WinDLL("kernel32",use_last_error=True)
    u=C.WinDLL("user32",use_last_error=True)
    k.CreateEventW.argtypes=[C.c_void_p,W.BOOL,W.BOOL,W.LPCWSTR]
    k.CreateEventW.restype=W.HANDLE
    k.CloseHandle.argtypes=[W.HANDLE]
    u.GetDlgItem.argtypes=[W.HWND,C.c_int];u.GetDlgItem.restype=W.HWND
    u.SendMessageTimeoutW.argtypes=[W.HWND,W.UINT,C.c_size_t,C.c_ssize_t,W.UINT,W.UINT,C.POINTER(C.c_size_t)]
    u.SendMessageTimeoutW.restype=C.c_ssize_t
    def read(root,id):
        h=u.GetDlgItem(root,id)
        assert h,"missing fixture oracle control"
        buf=C.create_unicode_buffer(2050);n=C.c_size_t()
        assert u.SendMessageTimeoutW(h,0x000d,len(buf),C.addressof(buf),3,1000,C.byref(n))
        assert n.value<=2048
        return buf.value
    name="Local\\OpenDiveProductionEdit-"+uuid.uuid4().hex
    event=k.CreateEventW(None,False,False,name)
    assert event
    child=None;rows=[]
    try:
        child=subprocess.Popen([fixture,"--fixture",name],stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
        with tempfile.TemporaryDirectory() as td:
            plan=pathlib.Path(td)/"plan.json"
            def run(steps,answers=None):
                plan.write_text(json.dumps({"version":1,"steps":steps},ensure_ascii=False),encoding="utf-8")
                result=subprocess.run([binary,td,"--execute","--trusted-workspace","--desktop","--plan",str(plan)],input=answers if answers is not None else "y\n"*len(steps),capture_output=True,text=True,encoding="utf-8",timeout=25)
                events=[v for l in result.stdout.splitlines() if (v:=json.loads(l)).get("route")=="desktop"]
                return result.returncode,events,result.stderr
            root=None
            for _ in range(20):
                code,events,err=run([{"type":"desktop_inspect"}])
                assert code==0,err
                windows=[w for w in events[0]["observation"]["windows"] if w["pid"]==child.pid and w["name"]=="OpenDive disposable UIA fixture"]
                if len(windows)==1:root=windows[0];break
                time.sleep(.1)
            assert root is not None,"fixture not ready"
            observe={"type":"desktop_edit_controls","window":root}
            code,events,err=run([observe]);assert code==0,err
            controls=events[0]["observation"]["controls"]
            assert len(controls)==2,"protected edit leaked or safe control missing"
            targets={v["target"]["control_id"]:v["target"] for v in controls}
            assert set(targets)=={103,104}
            for r in range(a.repetitions):
                cases=[(103,"ascii",f"line-{r}"),(103,"unicode",f"unicode \u03a9 {r}"),(103,"whitespace",f"  {r}  "),(104,"multiline",f"first {r}\r\nsecond"),(103,"clear","")]
                for id,case,value in cases:
                    old=read(root["handle"],id)
                    other=104 if id==103 else 103
                    old_other=read(root["handle"],other)
                    action={"type":"desktop_set_text","target":targets[id],"expected":old,"value":value}
                    try:
                        code,ev,err=run([action,observe])
                        actual=read(root["handle"],id)
                        unchanged=read(root["handle"],other)==old_other
                        ok=code==0 and len(ev)==2 and all(e["ok"] for e in ev) and ev[0]["observation"]["worker_pid"]==ev[1]["observation"]["worker_pid"] and actual==value and unchanged
                        row={"rep":r,"case":case,"verified":ok,"dispatch_us":ev[0]["observation"].get("dispatch_us") if ev else None,"other_unchanged":unchanged,"error":None if ok else err[-300:]}
                    except Exception as exc:
                        row={"rep":r,"case":case,"verified":False,"dispatch_us":None,"error":str(exc)}
                    rows.append(row);print("G2_PRODUCTION_EDIT_TRIAL",json.dumps(row),flush=True)
                    if not row["verified"]:raise RuntimeError("failed trial retained; no replay")
            old=read(root["handle"],103)
            bad={"type":"desktop_set_text","target":targets[103],"expected":old+"wrong","value":"must not write"}
            code,ev,err=run([bad]);assert code!=0 and read(root["handle"],103)==old
            bad["expected"]=old
            code,ev,err=run([bad],"n\n");assert code!=0 and read(root["handle"],103)==old
            bad["target"]=dict(targets[103],process_created=targets[103]["process_created"]^1)
            code,ev,err=run([bad]);assert code!=0 and read(root["handle"],103)==old
            print("G2_PRODUCTION_EDIT_DENIAL",json.dumps({"stale_text":True,"consent_denied":True,"stale_process":True,"oracle_unchanged":True}),flush=True)
    finally:
        if child is not None and child.poll() is None:
            child.terminate();child.wait(timeout=5)
        k.CloseHandle(event)
        values=sorted(r["dispatch_us"] for r in rows if r["verified"] and r["dispatch_us"] is not None)
        print("G2_PRODUCTION_EDIT_RESULT",json.dumps({"trials_attempted":len(rows),"trials_planned":a.repetitions*5,"verified":sum(r["verified"] for r in rows),"dispatch_p95_us":values[math.ceil(len(values)*.95)-1] if values else None,"scope":"five text cases on disposable native app through production Rust CLI"}),flush=True)

if __name__=="__main__":main()
