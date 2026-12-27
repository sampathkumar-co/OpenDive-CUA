"""Local non-elevated recovery replay. Original manifest; no personal windows or task substitutions."""
import hashlib
from capabilities import plan,typed_read
from owned import OwnedTree,candidates,resolve
import argparse,ctypes as C,json,math,os,pathlib,queue,subprocess,threading,time,tempfile,zipfile,traceback
from ctypes import wintypes as W
if not __debug__ or os.environ.get("OPENDIVE_PHYSICAL_VALIDATION")!="1":
    raise SystemExit("explicit physical validation required")
p=argparse.ArgumentParser();p.add_argument("--binary",required=True);p.add_argument("--manifest",required=True);p.add_argument("--app",required=True);p.add_argument("--out",required=True);p.add_argument("--revision",required=True);p.add_argument("--binary-sha256",required=True);a=p.parse_args()
assert os.name=="nt" and not C.windll.shell32.IsUserAnAdmin(),"non-elevated Windows session required"
assert subprocess.check_output(["git","rev-parse","HEAD"],text=True).strip()==a.revision,"revision mismatch"
assert not subprocess.check_output(["git","status","--porcelain","--untracked-files=no"],text=True).strip(),"tracked checkout dirty"
assert hashlib.sha256(pathlib.Path(a.binary).read_bytes()).hexdigest()==a.binary_sha256.lower(),"binary hash mismatch"
assert hashlib.sha256(pathlib.Path(a.manifest).read_text(encoding="utf8").encode()).hexdigest()=="ea377905fc5ad36df468525112f2b1c7c5c0ae44b3f7c13c2f245f9fb0a1f88e"
binary=str(pathlib.Path(a.binary).resolve());manifest=json.loads(pathlib.Path(a.manifest).read_text(encoding="utf-8"))
app=next(x for x in manifest["apps"] if x["id"]==a.app);out=pathlib.Path(a.out);out.mkdir(parents=True,exist_ok=False)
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
    r=subprocess.run([sys.executable,str(pathlib.Path(__file__).with_name("recovery_oracle.py")),payload],
                     capture_output=True,text=True,encoding="utf-8",timeout=20)
    if r.returncode:raise RuntimeError("oracle unavailable: "+r.stderr[-500:])
    matches=json.loads(r.stdout)
    assert len(matches)==1,("oracle match count",len(matches))
    return matches[0]
def negotiated(tree,s,goal,row):
    # One stable owned root: do not use a terminal observation error as
    # permission to try another window or mutate a different control.
    deadline=time.monotonic()+10;prev=[]
    while time.monotonic()<deadline:
        if not tree.pids():raise RuntimeError("no live supervised process")
        time.sleep(.35)
        roots=candidates(tree,eligible);row["window_count"]=len(roots)
        if len(roots)==1 and roots==prev:
            root=roots[0]
            v=s.act(dict(type="desktop_selection_observe",window=root,role=goal["role"],name=goal["name"]))
            assert v["verified"] and v["authorization"]=="proposal_only" and v["input_dispatched"] is False and v["task_outcome_verified"] is False
            action=v["action"];t=action["target"]
            assert action["type"] in ("desktop_uia_select","desktop_legacy_select")
            assert t["root"]==root and t["role"]==goal["role"] and t["name"]==goal["name"]
            assert candidates(tree,eligible)==roots and tree.owns(root["pid"])
            return root,action,roots
        prev=roots
    raise RuntimeError("no single stable owned window for negotiated selection")

def selection_identity(action,observed,selected):
    t=action["target"]
    if observed["name"]!=t["name"]:return False
    if action["type"]=="desktop_uia_select":
        return observed["automation_id"]==t["automation_id"] and observed.get("runtime")==t["runtime"] and observed["selected"] is selected
    legacy=observed.get("legacy",{})
    return legacy.get("parent")==t["parent"] and legacy.get("child")==t["child_id"] and legacy.get("selected") is selected

def task(goal,fixture):
    root=None;windows=[]
    started=time.perf_counter_ns();child=None;dispatch=[];phase="launch"
    row={"app":app["id"],"goal":goal["id"],"op":goal["op"],"verified":False,"false_success":False,"dispatch_us":dispatch}
    try:
        exe=os.path.expandvars(app["exe"])
        assert os.path.isfile(exe),"application unavailable"
        args=[os.path.expandvars(x.replace("{fixture}",str(fixture))) for x in app["args"]]
        child=OwnedTree(exe,args)
        with Session() as s:
            phase="window"
            if goal["op"]=="select" and goal.get("name") and goal["role"] in (50007,50013,50019,50024,50029):
                root,action,scope=negotiated(child,s,goal,row)
                row["route"]=action["type"]
                phase="independent precondition"
                before=oracle(root,goal)
                assert selection_identity(action,before,False),"selection oracle identity/state mismatch"
                assert child.owns(root["pid"]) and eligible(root) and candidates(child,eligible)==scope
                phase="dispatch"
                v=s.act(action);dispatch.append(v["dispatch_us"])
                assert v["verified"] and child.owns(root["pid"])
                phase="independent postcondition"
                try:after=oracle(root,goal)
                except Exception:row["oracle_unavailable"]=True;raise
                if not selection_identity(action,after,True):
                    row["false_success"]=True
                    raise RuntimeError("executor reported success but independent selection mismatched")
                row["verified"]=True
                return row
            root,x,scope=resolve(child,eligible,s,goal,row)
            t=x["target"]
            assert child.owns(root["pid"]) and eligible(root)
            phase="independent precondition"
            before=oracle(root,goal);assert before["name"]==t["name"] and before["automation_id"]==t["automation_id"],"oracle identity mismatch"
            row["capabilities"]={k:x.get(k) for k in ("select","expand","set_value","invoke")}
            row["oracle_has_value"]=before["value"] is not None
            row["oracle_selected"]=before["selected"]
            row["executor_has_value"]=x["value"] is not None
            op=goal["op"]
            if op=="read":
                # Read actual accessible text/value, not a launch count.
                row["typed_readback"]=typed_read(x,before)
                expected=before["value"] if before["value"] is not None else before["name"]
                if before["selected"] is not None:
                    row["typed_state_verified"]=x.get("selected") is before["selected"] and x["label"]==before["name"]
                assert row["typed_readback"],"typed readback mismatch"
                row["verified"]=True
                return row
            if op=="select" and not x.get("select"):
                row["alternate_expand"]=bool(x.get("expand") and before["expanded"]=="Collapsed")
                row["invoke_needs_witness"]=bool(x.get("invoke"))
            action,check=plan(x,goal,before)
            row["route"]=action["type"]
            phase="dispatch"
            assert child.owns(root["pid"]) and eligible(root) and candidates(child,eligible)==scope,"window ownership or modality changed"
            v=s.act(action);dispatch.append(v["dispatch_us"])
            assert v["verified"] and child.owns(root["pid"])
            phase="independent postcondition"
            # A changed combo name can invalidate the original exact selector;
            # fail rather than search for another control or adapt the goal.
            try:after=oracle(root,goal);ok=bool(check(after))
            except Exception:row["oracle_unavailable"]=True;raise
            if not ok:row["false_success"]=True;raise RuntimeError("executor reported success but independent state mismatched")
            row["verified"]=True
            return row
    except Exception as e:
        row["phase"]="discovery" if phase=="window" and row.get("window_count") else phase
        if getattr(e,"winerror",None) is not None:
            row["winerror"]=e.winerror
            row["api"]=getattr(e,"funcname",None)
        row["error"]=repr(e)[:240] if isinstance(e,(RuntimeError,AssertionError,OSError)) else type(e).__name__
        return row
    finally:
        row["elapsed_us"]=(time.perf_counter_ns()-started)//1000
        try:row["owned_process_cleanup"]=child is None or child.close()
        except Exception as err:row.update(owned_process_cleanup=False,cleanup_error=repr(err)[:160])
        if not row["owned_process_cleanup"]:row["verified"]=False
rows=[]
with tempfile.TemporaryDirectory(prefix="od-holdout-") as td:
    fixture=pathlib.Path(td);(fixture/"Alpha").mkdir();(fixture/"note.txt").write_text("holdout",encoding="utf-8")
    with zipfile.ZipFile(fixture/"sample.zip","w") as z:z.writestr("hello.txt","holdout")
    for goal in app["goals"]:
        if any(not t["owned_process_cleanup"] for t in rows):raise RuntimeError("cleanup failed")
        row=task(goal,fixture);row.update(rep=out.name,executor_commit=a.revision,binary_sha256=a.binary_sha256.lower());rows.append(row)
        print("G2_HOLDOUT_TRIAL",json.dumps(row),flush=True)
        (out/"trials.jsonl").write_text("".join(json.dumps(r)+"\n" for r in rows),encoding="utf-8")
v=sorted(t for r in rows for t in r["dispatch_us"])
summary={"app":app["id"],"planned":len(app["goals"]),"verified":sum(r["verified"] for r in rows),"false_successes":sum(r["false_success"] for r in rows),"dispatch_p95_us":v[math.ceil(.95*len(v))-1] if v else None,"executor_commit":a.revision,"binary_sha256":a.binary_sha256.lower(),"qualification":False}
(out/"summary.json").write_text(json.dumps(summary,indent=2),encoding="utf-8")
print("G2_HOLDOUT_RESULT",json.dumps(summary),flush=True)
# Failures are results, not infrastructure exceptions.
