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
    # Separate read-only UIA client. No OpenDive result fields passed except
    # already verified root HWND/PID. The selector comes from the frozen goal.
    env=dict(os.environ,OD_ORACLE_ROOT=str(root["handle"]),OD_ORACLE_PID=str(root["pid"]),OD_ORACLE_ROLE=str(goal["role"]),OD_ORACLE_NAME=goal.get("name",""),OD_ORACLE_HAS_NAME="1" if "name" in goal else "0")
    ps=r'''
[Console]::OutputEncoding=[System.Text.UTF8Encoding]::new($false)
$ErrorActionPreference='Stop'
Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName UIAutomationTypes
$r=[System.Windows.Automation.AutomationElement]::FromHandle([IntPtr][long]$env:OD_ORACLE_ROOT)
if($r.Current.ProcessId -ne [int]$env:OD_ORACLE_PID){throw 'oracle root PID'}
$condition=New-Object System.Windows.Automation.PropertyCondition([System.Windows.Automation.AutomationElement]::ProcessIdProperty,[int]$env:OD_ORACLE_PID)
$nodes=$r.FindAll([System.Windows.Automation.TreeScope]::Descendants,$condition)
if($nodes.Count -gt 4096){throw 'oracle inventory budget'}
$found=@();$roles=@{};$exact=0
foreach($n in $nodes){
  $c=$n.Current
  $key=[string]$c.ControlType.Id
  $roles[$key]++
  if($c.Name -ceq $env:OD_ORACLE_NAME){$exact++}
  if($c.ControlType.Id -ne [int]$env:OD_ORACLE_ROLE -or $c.IsOffscreen -or !$c.IsEnabled -or $c.IsPassword){continue}
  if($env:OD_ORACLE_HAS_NAME -eq '1' -and $c.Name -cne $env:OD_ORACLE_NAME){continue}
  $v=$null;$s=$null;$e=$null;$pattern=$null
  if($n.TryGetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern,[ref]$pattern)){$v=$pattern.Current.Value}
  $pattern=$null
  if($n.TryGetCurrentPattern([System.Windows.Automation.SelectionItemPattern]::Pattern,[ref]$pattern)){$s=$pattern.Current.IsSelected}
  $pattern=$null
  if($n.TryGetCurrentPattern([System.Windows.Automation.ExpandCollapsePattern]::Pattern,[ref]$pattern)){$e=$pattern.Current.ExpandCollapseState.ToString()}
   $found+=@{name=$c.Name;automation_id=$c.AutomationId;value=$v;selected=$s;expanded=$e}
}
ConvertTo-Json -InputObject @{found=@($found);roles=$roles;exact=$exact;count=$nodes.Count} -Compress -Depth 4
'''
    r=subprocess.run(["powershell","-NoProfile","-NonInteractive","-Command",ps],env=env,capture_output=True,text=True,encoding="utf-8",timeout=20)
    if r.returncode:raise RuntimeError("oracle unavailable: "+r.stderr[-500:])
    diag=json.loads(r.stdout);v=diag.pop("found");assert len(v)==1,("oracle match count",len(v),diag);return v[0]
def task(goal,fixture):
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
                m=[w for w in v["windows"] if w["pid"]==child.pid and w["name"]]
                if len(m)==1 and previous==m[0]:root=m[0];break
                previous=m[0] if len(m)==1 else None
                row["window_count"]=len(m)
            assert root,"no unique owned top-level window"
            pid=W.DWORD();assert u.GetWindowThreadProcessId(root["handle"],C.byref(pid)) and pid.value==child.pid
            phase="discovery"
            o=s.act({"type":"desktop_uia_observe","window":root})
            matches=[x for x in o["controls"] if x["target"]["role"]==goal["role"] and ("name" not in goal or x["target"]["name"]==goal["name"])]
            row["executor_role_count"]=sum(x["target"]["role"]==goal["role"] for x in o["controls"])
            row["executor_exact_names"]=sum(x["target"]["name"]==goal.get("name") for x in o["controls"])
            assert len(matches)==1,("executor match count",len(matches))
            x=matches[0];t=x["target"]
            phase="independent precondition"
            before=oracle(root,goal);assert before["name"]==t["name"] and before["automation_id"]==t["automation_id"],"oracle identity mismatch"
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
        row["phase"]=phase;row["error"]=repr(e)[:1000];return row
    finally:
        if child is not None and child.poll() is None:
            child.terminate()
            try:child.wait(timeout=5)
            except subprocess.TimeoutExpired:child.kill();child.wait(timeout=5)
        row["elapsed_us"]=(time.perf_counter_ns()-started)//1000
        row["owned_process_cleanup"]=child is None or child.poll() is not None
rows=[]
with tempfile.TemporaryDirectory(prefix="od-holdout-") as td:
    fixture=pathlib.Path(td);(fixture/"Alpha").mkdir();(fixture/"note.txt").write_text("holdout",encoding="utf-8")
    with zipfile.ZipFile(fixture/"sample.zip","w") as z:z.writestr("hello.txt","holdout")
    for goal in app["goals"]:
        row=task(goal,fixture);rows.append(row)
        print("G2_HOLDOUT_TRIAL",json.dumps(row),flush=True)
        (out/"trials.jsonl").write_text("".join(json.dumps(r)+"\n" for r in rows),encoding="utf-8")
v=sorted(t for r in rows for t in r["dispatch_us"])
summary={"app":app["id"],"planned":len(app["goals"]),"verified":sum(r["verified"] for r in rows),"false_successes":sum(r["false_success"] for r in rows),"dispatch_p95_us":v[math.ceil(.95*len(v))-1] if v else None,"executor_commit":os.environ["GITHUB_SHA"]}
(out/"summary.json").write_text(json.dumps(summary,indent=2),encoding="utf-8")
print("G2_HOLDOUT_RESULT",json.dumps(summary),flush=True)
# Failures are results, not infrastructure exceptions.
