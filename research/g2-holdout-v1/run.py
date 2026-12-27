"""Transfer replay of previously published goals. Runs exclusively on disposable Windows CI.
No input injection or manual completion. All planned tasks produce a row.
"""
import argparse,ctypes as C,json,math,os,pathlib,queue,subprocess,threading,time,tempfile,zipfile,traceback
from ctypes import wintypes as W
assert os.environ.get("GITHUB_ACTIONS")=="true" and os.environ.get("OPENDIVE_DISPOSABLE_HOLDOUT")=="1"
p=argparse.ArgumentParser();p.add_argument("--binary",required=True);p.add_argument("--manifest",required=True);p.add_argument("--app",required=True);p.add_argument("--out",required=True);a=p.parse_args()
binary=str(pathlib.Path(a.binary).resolve());manifest=json.loads(pathlib.Path(a.manifest).read_text(encoding="utf-8"))
app=next(x for x in manifest["apps"] if x["id"]==a.app);out=pathlib.Path(a.out);out.mkdir(parents=True,exist_ok=True)
assert len(manifest["apps"])==10 and sum(len(x["goals"]) for x in manifest["apps"])==50
u=C.WinDLL("user32",use_last_error=True)
u.GetWindowThreadProcessId.argtypes=[W.HWND,C.POINTER(W.DWORD)]
u.GetWindow.argtypes=[W.HWND,W.UINT];u.GetWindow.restype=W.HWND
u.IsWindowEnabled.argtypes=[W.HWND]
u.GetLastActivePopup.argtypes=[W.HWND];u.GetLastActivePopup.restype=W.HWND
def eligible(w):
    # Never target a disabled owner behind an active modal dialog.
    h=w["handle"]
    if not u.IsWindowEnabled(h):return False
    seen=set()
    while h and len(seen)<8:
        if h in seen:return False
        seen.add(h)
        owner=u.GetWindow(h,4)
        if not owner:return True
        pid=W.DWORD()
        if not u.GetWindowThreadProcessId(owner,C.byref(pid)) or pid.value!=w["pid"]:return False
        if u.IsWindowEnabled(owner) or u.GetLastActivePopup(owner)!=h:return False
        h=owner
    return False
class Session:
    def __enter__(self):
        self.p=subprocess.Popen([binary,"desktop-session","--execute","--trusted-desktop-session"],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.DEVNULL,text=True,encoding="utf-8")
        self.q=queue.Queue()
        def pump():
            for l in self.p.stdout:self.q.put(l)
            self.q.put(None)
        threading.Thread(target=pump,daemon=True).start()
        self.pid=None;self.seq=0
        assert self.read()["ready"];return self
    def read(self):
        line=self.q.get(timeout=20)
        if line is None:raise RuntimeError("executor session ended")
        return json.loads(line)
    def act(self,action):
        self.p.stdin.write(json.dumps(action)+"\n");self.p.stdin.flush()
        approval=self.read();assert approval["approval_required"] and approval["action"]==action
        self.p.stdin.write("y\n");self.p.stdin.flush()
        event=self.read()
        if not event["ok"]:raise RuntimeError(event)
        o=event["observation"];self.seq+=1
        if self.pid is None:self.pid=o["worker_pid"]
        assert o["worker_pid"]==self.pid and o["session_action_index"]==self.seq
        return o
    def __exit__(self,*_):
        self.p.stdin.close()
        try:self.p.wait(timeout=10)
        except subprocess.TimeoutExpired:self.p.kill();self.p.wait(timeout=5);raise
def oracle(root,goal):
    import sys
    payload=json.dumps([root["handle"],root["pid"],goal])
    r=subprocess.run([sys.executable,str(pathlib.Path(__file__).with_name("oracle.py")),payload],
                     capture_output=True,text=True,encoding="utf-8",timeout=20)
    if r.returncode:raise RuntimeError("oracle unavailable: "+r.stderr[-500:])
    matches=json.loads(r.stdout)
    assert len(matches)==1,("oracle match count",len(matches))
    return matches[0]
# Only collect metadata after a failed decision. Never retry or rescore a goal.
PROBE=r"""
import sys,json,time,collections
from oracle import U,CreateObject
h,pid,goal=json.loads(sys.argv[1])
ui=CreateObject(U.CUIAutomation,interface=U.IUIAutomation)
def sample():
    root=ui.ElementFromHandle(h)
    assert root.CurrentProcessId==pid and root.CurrentNativeWindowHandle==h
    q=ui.CreatePropertyCondition(U.UIA_ProcessIdPropertyId,pid)
    nodes=root.FindAll(U.TreeScope_Descendants,q)
    roles=collections.Counter()
    result=dict(total=nodes.Length,matching_role=0,exact=0,hidden=0,other_roles=[],lost=0,editable=0)
    for i in range(min(384,nodes.Length)):
        try:
            n=nodes.GetElement(i)
            if n.CurrentIsPassword or n.CurrentProcessId!=pid:continue
            role=n.CurrentControlType
            visible=n.CurrentIsEnabled and not n.CurrentIsOffscreen
            if visible:roles[role]+=1
            if role==goal['role'] and visible:result['matching_role']+=1
            if visible and role in (50004,50030) and n.GetCurrentPropertyValue(U.UIA_IsValuePatternAvailablePropertyId):
                result['editable']+=1
            if 'name' in goal and n.CurrentName!=goal['name']:continue
            if role==goal['role']:
                result['exact' if visible else 'hidden']+=1
            elif visible and 'name' in goal:result['other_roles'].append(role)
        except Exception:result['lost']+=1
    result['roles']=dict(roles)
    result['other_roles']=sorted(set(result['other_roles']))
    return result
first=sample()
time.sleep(1)
print(json.dumps([first,sample()]))
"""

def diagnose(child,root,goal,row,windows):
    import sys
    if child is None:return
    row["exit_code"]=child.poll()
    if row["exit_code"] is not None:return
    owned=[w for w in windows if w["pid"]==child.pid]
    row["roots"]=[dict(cls=w["class"][:48],enabled=bool(u.IsWindowEnabled(w["handle"])),
                       named=bool(w["name"]),owned=bool(u.GetWindow(w["handle"],4)),
                       eligible=eligible(w)) for w in owned[:6]]
    if root is None or root["pid"]!=child.pid or not eligible(root):return
    cmd=[sys.executable,"-c",PROBE,json.dumps([root["handle"],child.pid,goal])]
    r=subprocess.run(cmd,cwd=pathlib.Path(__file__).resolve().parent,capture_output=True,
                     text=True,encoding="utf-8",timeout=12)
    if r.returncode:row["probe_error"]="provider unavailable"
    else:row["probe"]=json.loads(r.stdout)

def task(goal,fixture):
    root=None;windows=[]
    started=time.perf_counter_ns();child=None;dispatch=[];phase="launch"
    row={"app":app["id"],"goal":goal["id"],"op":goal["op"],"verified":False,"false_success":False,"dispatch_us":dispatch}
    try:
        exe=os.path.expandvars(app["exe"])
        assert os.path.isfile(exe),"application unavailable"
        args=[os.path.expandvars(x.replace("{fixture}",str(fixture))) for x in app["args"]]
        child=subprocess.Popen([exe,*args],stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
        with Session() as s:
            phase="window"
            root=None;previous=None
            for _ in range(20):
                if child.poll() is not None:raise RuntimeError("launcher exited/delegated; no verified owned window")
                time.sleep(.5)
                v=s.act({"type":"desktop_inspect"})
                assert not v["truncated"],"incomplete window inventory"
                windows=v["windows"]
                m=[w for w in v["windows"] if w["pid"]==child.pid and w["name"] and eligible(w)]
                if len(m)==1 and previous==m[0]:root=m[0];break
                previous=m[0] if len(m)==1 else None
                row["window_count"]=len(m)
            assert root and eligible(root),"no unique enabled application root or verified owned modal"
            pid=W.DWORD();assert u.GetWindowThreadProcessId(root["handle"],C.byref(pid)) and pid.value==child.pid
            phase="discovery"
            o=s.act({"type":"desktop_uia_observe_role","window":root,"role":goal["role"]})
            matches=[x for x in o["controls"] if x["target"]["role"]==goal["role"] and ("name" not in goal or x["target"]["name"]==goal["name"])]
            row["executor_role_count"]=sum(x["target"]["role"]==goal["role"] for x in o["controls"])
            row["executor_exact_names"]=sum(x["target"]["name"]==goal.get("name") for x in o["controls"])
            assert len(matches)==1,("executor match count",len(matches))
            x=matches[0];t=x["target"]
            phase="independent precondition"
            before=oracle(root,goal);assert before["name"]==t["name"] and before["automation_id"]==t["automation_id"],"oracle identity mismatch"
            row["capabilities"]={k:x.get(k) for k in ("select","expand","set_value","invoke")}
            row["oracle_has_value"]=before["value"] is not None
            row["oracle_selected"]=before["selected"]
            row["executor_has_value"]=x["value"] is not None
            op=goal["op"]
            if op=="read":
                # Read actual accessible text/value, not a launch count.
                expected=before["value"] if before["value"] is not None else before["name"]
                assert x["value"] is not None and x["value"]==expected,"readback mismatch"
                row["verified"]=True
                return row
            if op=="select":
                assert x["select"] and x["value"]=="0" and before["selected"] is False,"not an actionable unselected item"
                action={"type":"desktop_uia_select","target":t}
                check=lambda z:z["selected"] is True
            elif op=="edit":
                assert x["set_value"] and x["value"]==before["value"] and before["value"]!=goal["value"],"not an actionable edit"
                action={"type":"desktop_uia_set_value","target":t,"expected":x["value"],"value":goal["value"]}
                check=lambda z:z["value"]==goal["value"]
            elif op=="expand":
                assert x["expand"] and x["value"]=="0" and before["expanded"]=="Collapsed","not a collapsed combo"
                action={"type":"desktop_uia_expand","target":t,"expected":False,"value":True}
                check=lambda z:z["expanded"]=="Expanded"
            else:raise RuntimeError("unsupported frozen goal")
            phase="dispatch"
            assert child.poll() is None and eligible(root),"window ownership or modality changed"
            v=s.act(action);dispatch.append(v["dispatch_us"])
            phase="independent postcondition"
            # A changed combo name can invalidate the original exact selector;
            # fail rather than search for another control or adapt the goal.
            try:after=oracle(root,goal);ok=bool(check(after))
            except Exception:row["oracle_unavailable"]=True;raise
            if not ok:row["false_success"]=True;raise RuntimeError("executor reported success but independent state mismatched")
            row["verified"]=True
            return row
    except Exception as e:
        row["phase"]=phase;row["error"]=repr(e)[:1000]
        ended=time.perf_counter_ns()
        try:diagnose(child,root,goal,row,windows)
        except Exception as exc:row["probe_error"]=type(exc).__name__
        row["diagnostic_us"]=(time.perf_counter_ns()-ended)//1000
        return row
    finally:
        if child is not None and child.poll() is None:
            child.terminate()
            try:child.wait(timeout=5)
            except subprocess.TimeoutExpired:child.kill();child.wait(timeout=5)
        row["elapsed_us"]=(time.perf_counter_ns()-started)//1000-row.get("diagnostic_us",0)
        row["owned_process_cleanup"]=child is None or child.poll() is not None
rows=[]
with tempfile.TemporaryDirectory(prefix="od-holdout-") as td:
    fixture=pathlib.Path(td);(fixture/"Alpha").mkdir();(fixture/"note.txt").write_text("holdout",encoding="utf-8")
    with zipfile.ZipFile(fixture/"sample.zip","w") as z:z.writestr("hello.txt","holdout")
    for goal in app["goals"]:
        row=task(goal,fixture);row["rep"]=out.name;rows.append(row)
        print("G2_HOLDOUT_TRIAL",json.dumps(row),flush=True)
        (out/"trials.jsonl").write_text("".join(json.dumps(r)+"\n" for r in rows),encoding="utf-8")
v=sorted(t for r in rows for t in r["dispatch_us"])
summary={"app":app["id"],"planned":len(app["goals"]),"verified":sum(r["verified"] for r in rows),"false_successes":sum(r["false_success"] for r in rows),"dispatch_p95_us":v[math.ceil(.95*len(v))-1] if v else None,"executor_commit":os.environ["GITHUB_SHA"]}
(out/"summary.json").write_text(json.dumps(summary,indent=2),encoding="utf-8")
print("G2_HOLDOUT_RESULT",json.dumps(summary),flush=True)
# Failures are results, not infrastructure exceptions.
