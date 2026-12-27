"""Real Windows Calculator campaign (test-owned activation, not production launch).
Six fixed distinct arithmetic/editing goals, five repetitions. Separate .NET
UIA display readback and arithmetic expectations. Never reuse an existing app.
Run only on an authorized interactive test machine. No global input or clipboard.
"""
import argparse,ctypes as C,json,math,os,pathlib,queue,subprocess,threading,time
from ctypes import wintypes as W

# This harness answers approvals itself. Plain piped input is refused by default.
os.environ.setdefault("OPENDIVE_SUPERVISED_STDIN", "1")
p=argparse.ArgumentParser();p.add_argument("--binary",required=True);p.add_argument("--repetitions",type=int,default=5);p.add_argument("--binary-operations",action="store_true");p.add_argument("--structured-goals",action="store_true");p.add_argument("--batch-discovery",action="store_true");a=p.parse_args()
assert not a.batch_discovery or a.structured_goals
assert not (a.binary_operations and a.structured_goals),"appearance witness goals not implemented"
assert 1<=a.repetitions<=5
binary=str(pathlib.Path(a.binary).resolve())
CASES={
    "square":[("num3Button","3"),("xpower2Button","9")],
    "square_root":[("num9Button","9"),("squareRootButton","3")],
    "reciprocal":[("num4Button","4"),("invertButton","0.25")],
    "negate":[("num7Button","7"),("negateButton","-7")],
    "backspace":[("num4Button","4"),("num2Button","42"),("backSpaceButton","4")],
    "clear_entry":[("num8Button","8"),("clearEntryButton","0")],
}
if a.binary_operations:
    CASES={
      "addition":[("num8Button","8"),("plusButton","Expression is 8 + ","appear"),("num2Button","2"),("equalButton","10")],
      "subtraction":[("num8Button","8"),("minusButton","Expression is 8 Minus ( ","appear"),("num2Button","2"),("equalButton","6")],
      "multiplication":[("num8Button","8"),("multiplyButton","Expression is 8 × ","appear"),("num2Button","2"),("equalButton","16")],
      "division":[("num8Button","8"),("divideButton","Expression is 8 ÷ ","appear"),("num2Button","2"),("equalButton","4")],
    }
u=C.WinDLL("user32",use_last_error=True);k=C.WinDLL("kernel32",use_last_error=True)
u.GetWindowThreadProcessId.argtypes=[W.HWND,C.POINTER(W.DWORD)]
u.GetWindowTextW.argtypes=[W.HWND,W.LPWSTR,C.c_int]
u.IsWindow.argtypes=[W.HWND];u.IsWindow.restype=W.BOOL
u.PostMessageW.argtypes=[W.HWND,W.UINT,C.c_size_t,C.c_ssize_t];u.PostMessageW.restype=W.BOOL
CB=C.WINFUNCTYPE(W.BOOL,W.HWND,W.LPARAM)
u.EnumChildWindows.argtypes=[W.HWND,CB,W.LPARAM]
k.OpenProcess.argtypes=[W.DWORD,W.BOOL,W.DWORD];k.OpenProcess.restype=W.HANDLE
k.WaitForSingleObject.argtypes=[W.HANDLE,W.DWORD];k.WaitForSingleObject.restype=W.DWORD
k.CloseHandle.argtypes=[W.HANDLE]
def ps(s):
    r=subprocess.run(["powershell","-NoProfile","-NonInteractive","-Command","[Console]::OutputEncoding=[System.Text.UTF8Encoding]::new($false); "+s],capture_output=True,text=True,encoding="utf-8",timeout=12)
    assert r.returncode==0,r.stderr
    return r.stdout.strip()
def calc_pids():
    s=ps("@(Get-Process -Name CalculatorApp,Calculator,calc -ErrorAction SilentlyContinue | Select-Object -ExpandProperty Id) | ConvertTo-Json -Compress")
    if not s:return set()
    v=json.loads(s);return {v} if isinstance(v,int) else set(v)
def child_ids(h):
    found=set()
    @CB
    def cb(hwnd,_):
        n=W.DWORD();u.GetWindowThreadProcessId(hwnd,C.byref(n));found.add(n.value);return True
    u.EnumChildWindows(h,cb,0)
    return found
def oracle(hwnd,id="CalculatorResults"):
    # Separate client, fixed automation ID, no OpenDive output used.
    return json.loads(ps(f"Add-Type -AssemblyName UIAutomationClient; Add-Type -AssemblyName UIAutomationTypes; $r=[System.Windows.Automation.AutomationElement]::FromHandle([IntPtr]{int(hwnd)}); $p=New-Object System.Windows.Automation.PropertyCondition([System.Windows.Automation.AutomationElement]::AutomationIdProperty,'{id}'); $v=$r.FindAll([System.Windows.Automation.TreeScope]::Descendants,$p); if($v.Count -ne 1){{throw 'display ambiguous'}}; $v.Item(0).Current.Name | ConvertTo-Json -Compress"))
class Session:
    def __enter__(self):
        self.p=subprocess.Popen([binary,"desktop-session","--execute","--trusted-desktop-session"]+(["--goals"] if a.structured_goals else []),stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.DEVNULL,text=True,encoding="utf-8")
        self.q=queue.Queue()
        def pump():
            for l in self.p.stdout:self.q.put(l)
            self.q.put(None)
        threading.Thread(target=pump,daemon=True).start()
        assert self.read()["ready"];self.pid=None;self.seq=0;return self
    def read(self):
        line=self.q.get(timeout=20);assert line is not None,"session ended";return json.loads(line)
    def act(self,a):
        frame={"request":"action","action":a} if globals()["a"].structured_goals else a
        self.p.stdin.write(json.dumps(frame)+"\n");self.p.stdin.flush();v=self.read();assert v["approval_required"] and v["action"]==a,v
        self.p.stdin.write("y\n");self.p.stdin.flush();v=self.read();assert v["ok"],v
        o=v["observation"];self.seq+=1
        if self.pid is None:self.pid=o["worker_pid"]
        assert o["worker_pid"]==self.pid and o["session_action_index"]==self.seq
        return o
    def invoke_goal(self,scope,id,old,value):
        q={"window":scope["child"],"hosted":scope,"process_created":scope["child_created"],"path":[],"parent_runtime":[],"offset":0,"limit":16}
        query={"capability":"invoke","automation_id":id};witness={"capability":"read","automation_id":"CalculatorResults"}
        frame={"request":"goal","goal":{"scope":q,"query":query,"desired":{"kind":"invoke","witness":witness,"value":value}}}
        batch=globals()["a"].batch_discovery
        if batch:frame["goal"]["batch_discovery"]=True
        count=2 if batch else 3
        self.p.stdin.write(json.dumps(frame)+"\n");self.p.stdin.flush();observed=[]
        start=time.perf_counter_ns()
        while True:
            v=self.read()
            if v.get("goal_done"):
                assert v["ok"] and len(observed)==count,v
                return v["observation"]["result"],(time.perf_counter_ns()-start)//1000
            assert v["approval_required"] and len(observed)<count,v
            action=v["action"]
            if batch and not observed:
                assert action["type"]=="desktop_uia_search_batch" and action["request"]["root"]==q and action["request"]["queries"]==[query,witness]
            elif not batch and len(observed)<2:
                assert action["type"]=="desktop_uia_search" and action["request"]["root"]==q
                assert action["request"]["query"]==(query if not observed else witness)
            else:
                assert action["type"]=="desktop_uia_invoke" and action["target"]["automation_id"]==id
                assert action["target"]["hosted"]==scope and action["witness"]["hosted"]==scope
                assert action["witness"]["automation_id"]=="CalculatorResults" and action["expected"]==old and action["value"]==value
            self.p.stdin.write("y\n");self.p.stdin.flush();r=self.read();assert r["ok"],r
            o=r["observation"];self.seq+=1
            assert o["worker_pid"]==self.pid and o["session_action_index"]==self.seq
            observed.append(o)
    def __exit__(self,*_):
        self.p.stdin.close()
        try:self.p.wait(timeout=10)
        except subprocess.TimeoutExpired:self.p.kill();self.p.wait(timeout=5);raise
def pick(cs,id):
    v=[x for x in cs if x["target"]["automation_id"]==id]
    assert len(v)==1,("missing/ambiguous target",id);return v[0]
def goal(case,steps,rep):
    assert not calc_pids(),"pre-existing calculator process; no action"
    host=None;owned=None;scope=None;dispatch=[];goal_us=[];profile=[];start=time.perf_counter_ns()
    try:
        subprocess.Popen([os.path.join(os.environ["SystemRoot"],"System32","calc.exe")])
        with Session() as s:
            for i in range(8):
                time.sleep(.3);ids=calc_pids();ws=s.act({"type":"desktop_inspect"})["windows"]
                matches=[w for w in ws if w["class"]=="ApplicationFrameWindow" and w["name"]=="Calculator" and child_ids(w["handle"])&ids]
                if len(matches)==1:host=matches[0];break
            assert host,"no unique fresh hosted calculator"
            scope=s.act({"type":"desktop_hosted_discover","host":host})["scope"]
            assert scope["child"]["pid"] in calc_pids()
            owned=k.OpenProcess(0x100000,False,scope["child"]["pid"]);assert owned and k.WaitForSingleObject(owned,0)==258
            observe={"type":"desktop_hosted_observe","scope":scope}
            cs=s.act(observe)["controls"]
            assert pick(cs,"Header")["target"]["name"]=="Standard Calculator mode","not standard calculator mode"
            display=pick(cs,"CalculatorResults")
            assert display["value"]=="Display is 0" and oracle(scope["child"]["handle"])=="Display is 0","initial display not zero"
            for step in steps:
                id,value=step[:2]
                if len(step)==3:
                    t=pick(cs,id);assert t["invoke"]
                    assert not any(x["target"]["automation_id"]=="CalculatorExpression" for x in cs)
                    v=s.act({"type":"desktop_uia_invoke_appear","target":t["target"],"witness_id":"CalculatorExpression","expected_name":value})
                    dispatch.append(v["dispatch_us"])
                    profile.append({"automation_id":id,"operation":"invoke_appear",**{k:v[k] for k in ("dispatch_us","prepare_us","verify_us","dispatch_route") if k in v}})
                    assert oracle(scope["child"]["handle"],"CalculatorExpression")==value,"independent expression mismatch"
                    cs=s.act(observe)["controls"]
                    assert pick(cs,"CalculatorExpression")["value"]==value
                    continue
                expected="Display is "+value
                t=pick(cs,id);assert t["invoke"]
                display=pick(cs,"CalculatorResults")
                if a.structured_goals:
                    v,elapsed=s.invoke_goal(scope,id,display["value"],expected);goal_us.append(elapsed)
                else:v=s.act({"type":"desktop_uia_invoke","target":t["target"],"witness":display["target"],"expected":display["value"],"value":expected})
                dispatch.append(v["dispatch_us"])
                profile.append({"automation_id":id,"operation":"invoke",**{k:v[k] for k in ("dispatch_us","prepare_us","verify_us","dispatch_route") if k in v}})
                assert oracle(scope["child"]["handle"])==expected,"independent display mismatch"
                cs=s.act(observe)["controls"]
                assert pick(cs,"CalculatorResults")["value"]==expected
            return {"case":case,"rep":rep,"verified":True,"dispatch_us":dispatch,"goal_us":goal_us,"action_profile":profile,"elapsed_us":(time.perf_counter_ns()-start)//1000}
    finally:
        if host and owned and k.WaitForSingleObject(owned,0)==258:
            h=host["handle"];title=C.create_unicode_buffer(256);u.GetWindowTextW(h,title,256)
            pid=W.DWORD();u.GetWindowThreadProcessId(h,C.byref(pid))
            assert u.IsWindow(h) and title.value=="Calculator" and pid.value==host["pid"] and scope["child"]["pid"] in child_ids(h),"cleanup identity changed; no close"
            assert u.PostMessageW(h,0x10,0,0)
            assert k.WaitForSingleObject(owned,5000)==0,"test calculator did not exit"
        if owned:k.CloseHandle(owned)
rows=[]
for rep in range(a.repetitions):
    for case,steps in CASES.items():
        try:row=goal(case,steps,rep)
        except Exception as exc:row={"case":case,"rep":rep,"verified":False,"error":repr(exc)}
        rows.append(row);print("G2_CALCULATOR_TRIAL",json.dumps(row),flush=True)
        if calc_pids():
            print("G2_CALCULATOR_STOP existing or unclosed app; no further activation",flush=True);break
    else:continue
    break
v=sorted(x for r in rows if r["verified"] for x in r["dispatch_us"])
result={"planned":len(CASES)*a.repetitions,"attempted":len(rows),"verified":sum(r["verified"] for r in rows),"distinct_verified":len({r["case"] for r in rows if r["verified"]}),"dispatch_p95_us":v[math.ceil(len(v)*.95)-1] if v else None,"scope":"test-owned packaged Calculator, production hosted UIA actions; not production activation"}
print("G2_CALCULATOR_RESULT",json.dumps(result),flush=True)
assert result["verified"]==result["planned"]
