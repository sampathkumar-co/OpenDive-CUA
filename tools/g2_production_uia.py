"""Exercise production Rust UIA actions on a disposable application.
Independent HWND-based oracle; no user's open application is mutated."""
import argparse,ctypes as C,json,math,pathlib,subprocess,tempfile,time,uuid
from ctypes import wintypes as W
import os

# This harness answers approvals itself. Plain piped input is refused by default.
os.environ.setdefault("OPENDIVE_SUPERVISED_STDIN", "1")

def main():
    p=argparse.ArgumentParser()
    p.add_argument("--binary",required=True);p.add_argument("--fixture",required=True)
    p.add_argument("--repetitions",type=int,default=30);a=p.parse_args()
    assert 1<=a.repetitions<=30
    binary=str(pathlib.Path(a.binary).resolve());fixture=str(pathlib.Path(a.fixture).resolve())
    k=C.WinDLL("kernel32",use_last_error=True);u=C.WinDLL("user32",use_last_error=True)
    k.CreateEventW.argtypes=[C.c_void_p,W.BOOL,W.BOOL,W.LPCWSTR];k.CreateEventW.restype=W.HANDLE
    k.CloseHandle.argtypes=[W.HANDLE]
    u.GetDlgItem.argtypes=[W.HWND,C.c_int];u.GetDlgItem.restype=W.HWND
    u.SendMessageTimeoutW.argtypes=[W.HWND,W.UINT,C.c_size_t,C.c_ssize_t,W.UINT,W.UINT,C.POINTER(C.c_size_t)]
    u.SendMessageTimeoutW.restype=C.c_ssize_t
    def send(h,msg,w=0,l=0):
        n=C.c_size_t();assert h and u.SendMessageTimeoutW(h,msg,w,l,3,1000,C.byref(n))
        return n.value
    def read(root,id):
        buf=C.create_unicode_buffer(2050)
        n=send(u.GetDlgItem(root,id),0xd,len(buf),C.addressof(buf))
        assert n<=2048;return buf.value
    def state(root):
        return {101:read(root,105),102:bool(send(u.GetDlgItem(root,102),0xf0)),103:read(root,103),104:read(root,104)}
    name="Local\\OpenDiveProductionUIA-"+uuid.uuid4().hex
    event=k.CreateEventW(None,False,False,name);assert event
    child=None;rows=[]
    try:
        child=subprocess.Popen([fixture,"--fixture",name],stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
        with tempfile.TemporaryDirectory() as td:
            plan=pathlib.Path(td)/"plan.json"
            def run(steps,answers=None):
                plan.write_text(json.dumps({"version":1,"steps":steps},ensure_ascii=False),encoding="utf-8")
                r=subprocess.run([binary,td,"--execute","--trusted-workspace","--desktop","--plan",str(plan)],input=answers if answers is not None else "y\n"*len(steps),capture_output=True,text=True,encoding="utf-8",timeout=30)
                return r.returncode,[v for line in r.stdout.splitlines() if (v:=json.loads(line)).get("route")=="desktop"],r.stderr
            root=None
            for _ in range(20):
                code,ev,err=run([{"type":"desktop_inspect"}]);assert code==0,err
                windows=[w for w in ev[0]["observation"]["windows"] if w["pid"]==child.pid and w["name"]=="OpenDive disposable UIA fixture"]
                if len(windows)==1:root=windows[0];break
                time.sleep(.1)
            assert root,"fixture not ready"
            observe={"type":"desktop_uia_observe","window":root}
            code,ev,err=run([observe]);assert code==0,err
            controls=ev[0]["observation"]["controls"]
            print("G2_UIA_CONTROL_DISCOVERY",json.dumps([{"id":v["target"]["automation_id"],"role":v["target"]["role"],"name":v["target"]["name"],"set_value":v["set_value"],"toggle":v["toggle"],"invoke":v["invoke"]} for v in controls]),flush=True)
            assert all(v["target"]["automation_id"]!="106" and v.get("value")!="PRIVATE_WINDOWS_FIXTURE" for v in controls),"password exposure"
            def lookup(id,role):
                matches=[v for v in controls if v["target"]["automation_id"]==str(id) and v["target"]["role"]==role]
                assert len(matches)==1,("missing or ambiguous UIA target",id,role)
                return matches[0]["target"]
            for rep in range(a.repetitions):
                for case in ("invoke","toggle_on","toggle_off","single","multi"):
                    old=state(root["handle"]);expected=dict(old)
                    if case=="invoke":
                        target=lookup(101,50000);witness=lookup(105,50020)
                        expected[101]=str(int(old[101])+1)
                        action={"type":"desktop_uia_invoke","target":target,"witness":witness,"expected":old[101],"value":expected[101]}
                    elif case.startswith("toggle"):
                        expected[102]=case=="toggle_on"
                        action={"type":"desktop_uia_toggle","target":lookup(102,50002),"expected":old[102],"value":expected[102]}
                    else:
                        id=103 if case=="single" else 104
                        expected[id]=f"single {rep}" if id==103 else f"multi {rep}\r\nline 2"
                        action={"type":"desktop_uia_set_value","target":lookup(id,50004),"expected":old[id],"value":expected[id]}
                    try:
                        code,ev,err=run([action,observe])
                        actual=state(root["handle"])
                        ok=code==0 and len(ev)==2 and all(v["ok"] for v in ev) and ev[0]["observation"]["worker_pid"]==ev[1]["observation"]["worker_pid"] and actual==expected
                        row={"rep":rep,"case":case,"verified":ok,"prepare_us":ev[0]["observation"].get("prepare_us") if ev else None,"verify_us":ev[0]["observation"].get("verify_us") if ev else None,"dispatch_us":ev[0]["observation"].get("dispatch_us") if ev else None,"error":None if ok else err[-500:],"oracle":actual==expected}
                    except Exception as exc:
                        row={"rep":rep,"case":case,"verified":False,"dispatch_us":None,"error":str(exc)}
                    rows.append(row);print("G2_PRODUCTION_UIA_TRIAL",json.dumps(row),flush=True)
                    if not row["verified"]:raise RuntimeError("failed trial retained; no replay")
                    controls=ev[1]["observation"]["controls"]
            old=state(root["handle"])
            bad={"type":"desktop_uia_set_value","target":lookup(103,50004),"expected":old[103]+"wrong","value":"must not write"}
            code,_,_=run([bad]);assert code!=0 and state(root["handle"])==old
            bad["expected"]=old[103];code,_,_=run([bad],"n\n");assert code!=0 and state(root["handle"])==old
            bad["target"]=dict(bad["target"],process_created=bad["target"]["process_created"]^1)
            code,_,_=run([bad]);assert code!=0 and state(root["handle"])==old
            physical=lookup(103,50004)
            assert physical.get("native_handle"),"missing physical identity for fixture edit"
            bad["target"]=dict(physical,native_handle=lookup(104,50004)["native_handle"])
            code,_,_=run([bad]);assert code!=0 and state(root["handle"])==old
            bad["target"]=dict(physical,runtime=[physical["runtime"][0]^1]+physical["runtime"][1:])
            code,_,_=run([bad]);assert code!=0 and state(root["handle"])==old
            print("G2_PRODUCTION_UIA_DENIAL",json.dumps({"stale_state":True,"consent_denied":True,"stale_process":True,"swapped_native_handle":True,"stale_runtime_id":True,"oracle_unchanged":True}),flush=True)
    finally:
        if child and child.poll() is None:child.terminate();child.wait(timeout=5)
        k.CloseHandle(event)
        v=sorted(r["dispatch_us"] for r in rows if r["verified"] and r["dispatch_us"] is not None)
        print("G2_PRODUCTION_UIA_RESULT",json.dumps({"trials_attempted":len(rows),"trials_planned":a.repetitions*5,"verified":sum(r["verified"] for r in rows),"dispatch_p95_us":v[math.ceil(len(v)*.95)-1] if v else None,"scope":"five native UIA actions on disposable application through Rust CLI"}),flush=True)
if __name__=="__main__":main()
