"""Real, disposable Windows applications, not custom UI fixtures.
External file creation and application launch are setup, never scored actions.
The production executor performs the UI observations and edits. No manual
completion, arbitrary keyboard events, retries or fallback to file APIs for
scored work. These are known development tasks, not a blind holdout.
"""
import argparse,ctypes as C,json,os,pathlib,queue,subprocess,tempfile,threading,time,zipfile,math
from ctypes import wintypes as W

# This harness answers approvals itself. Plain piped input is refused by default.
os.environ.setdefault("OPENDIVE_SUPERVISED_STDIN", "1")
assert os.environ.get("GITHUB_ACTIONS")=="true" and os.environ.get("OPENDIVE_REAL_WORK_CI")=="1"
p=argparse.ArgumentParser();p.add_argument("--binary",required=True);p.add_argument("--out",required=True);a=p.parse_args()
binary=str(pathlib.Path(a.binary).resolve());out=pathlib.Path(a.out);out.mkdir(parents=True,exist_ok=True)
u=C.WinDLL("user32",use_last_error=True);k=C.WinDLL("kernel32",use_last_error=True)
u.GetWindowThreadProcessId.argtypes=[W.HWND,C.POINTER(W.DWORD)]
u.SendMessageTimeoutW.argtypes=[W.HWND,W.UINT,C.c_size_t,C.c_ssize_t,W.UINT,W.UINT,C.POINTER(C.c_size_t)];u.SendMessageTimeoutW.restype=C.c_ssize_t
k.OpenProcess.argtypes=[W.DWORD,W.BOOL,W.DWORD];k.OpenProcess.restype=W.HANDLE
k.GetProcessTimes.argtypes=[W.HANDLE,*([C.POINTER(W.FILETIME)]*4)];k.CloseHandle.argtypes=[W.HANDLE]
k.WaitForSingleObject.argtypes=[W.HANDLE,W.DWORD];k.WaitForSingleObject.restype=W.DWORD
class Session:
    def __init__(self,goals=False):self.goals=goals
    def __enter__(self):
        self.p=subprocess.Popen([binary,"desktop-session","--execute","--trusted-desktop-session"]+(["--goals"] if self.goals else []),stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.DEVNULL,text=True,encoding="utf-8")
        self.q=queue.Queue()
        def pump():
            for l in self.p.stdout:self.q.put(l)
            self.q.put(None)
        threading.Thread(target=pump,daemon=True).start()
        assert self.read()["ready"];self.pid=None;self.seq=0;self.trace=[];return self
    def read(self):
        l=self.q.get(timeout=20);assert l is not None,"session ended";return json.loads(l)
    def act(self,a):
        start=time.perf_counter_ns()
        frame={"request":"action","action":a} if self.goals else a
        self.p.stdin.write(json.dumps(frame)+"\n");self.p.stdin.flush();v=self.read()
        assert v["approval_required"] and v["action"]==a,v
        self.p.stdin.write("y\n");self.p.stdin.flush();v=self.read()
        elapsed=(time.perf_counter_ns()-start)//1000
        self.trace.append({"type":a["type"],"ok":v["ok"],"elapsed_us":elapsed,"dispatch_us":v.get("observation",{}).get("dispatch_us")})
        assert v["ok"],v
        o=v["observation"];self.seq+=1
        if self.pid is None:self.pid=o["worker_pid"]
        assert o["worker_pid"]==self.pid and o["session_action_index"]==self.seq
        return o
    def goal(self,frame,checks):
        assert self.goals
        self.p.stdin.write(json.dumps(frame)+"\n");self.p.stdin.flush();observed=[]
        while True:
            v=self.read()
            if v.get("goal_done"):
                assert v["ok"] and len(observed)==len(checks),v
                return v["observation"],observed
            assert v["approval_required"] and len(observed)<len(checks),v
            a=v["action"];checks[len(observed)](a,observed)
            start=time.perf_counter_ns()
            self.p.stdin.write("y\n");self.p.stdin.flush();v=self.read()
            assert v["ok"],v
            o=v["observation"];self.seq+=1
            assert o["worker_pid"]==self.pid and o["session_action_index"]==self.seq
            self.trace.append({"type":a["type"],"ok":True,"elapsed_us":(time.perf_counter_ns()-start)//1000,"dispatch_us":o.get("dispatch_us")})
            observed.append(o)
    def __exit__(self,*_):
        self.p.stdin.close()
        try:self.p.wait(timeout=10)
        except subprocess.TimeoutExpired:self.p.kill();self.p.wait(timeout=5);raise
def created(pid):
    h=k.OpenProcess(0x1000,False,pid);assert h
    try:
        t=[W.FILETIME() for _ in range(4)];assert k.GetProcessTimes(h,*[C.byref(x) for x in t])
        return t[0].dwHighDateTime<<32|t[0].dwLowDateTime
    finally:k.CloseHandle(h)
def root_for(s,child):
    # Same bounded readiness window for every externally launched app.
    # Waiting for a window is not mutation replay. Never guess ownership.
    deadline=time.monotonic()+10
    diagnostics=[];previous=None
    for _ in range(10):
        assert child.poll() is None,"application launcher exited or delegated"
        time.sleep(min(.8,max(0,deadline-time.monotonic())))
        g=s.act({"type":"desktop_window_graph"})
        owned=[x for x in g["windows"] if x["window"]["pid"]==child.pid]
        matches=[x for x in owned if x["window"]["name"]]
        diagnostics.append({"owned_windows":len(owned),"named_windows":len(matches),"classes":[x["window"]["class"] for x in owned],"snapshot_stable":g["snapshot_stable"]})
        if len(matches)==1:
            w=matches[0];assert w["process_created"]==created(child.pid)
            # Require two consecutive identical owned-window identities. A
            # splash/document title transition is not yet a ready window.
            if previous==w:return w["window"],w["process_created"]
            previous=w
        else:previous=None
        if time.monotonic()>=deadline:break
    raise RuntimeError(("no uniquely owned application window",diagnostics))
def explore(s,root,creation,predicate,budget=22):
    pending=[([],[])];seen=set();found=[];sample=[];pages=0;skipped=0
    # All visible siblings are considered at each visited page. No first
    # candidate is acted upon; a positive match is only read, or independently
    # reviewed for exact identity. Depth and page exhaustion are failures.
    containers={50008,50009,50018,50021,50023,50025,50026,50028,50029,50030,50032,50033,50035,50036,50037,50039}
    budget=min(budget,31-s.seq)
    while pending:
        path,runtime=pending.pop(0);offset=0
        while offset is not None:
            assert pages<budget,("exploration budget",sample[:30])
            q={"window":root,"process_created":creation,"path":path,"parent_runtime":runtime,"offset":offset,"limit":16}
            v=s.act({"type":"desktop_uia_page","request":q});pages+=1
            assert not v["budget_exhausted"],"incomplete sibling page"
            skipped+=v["skipped"]
            for n in v["nodes"]:
                key=tuple(n["path"]);assert key not in seen,"tree path repeated";seen.add(key)
                sample.append({"role":n["role"],"name":n["name"][:160],"id":n["automation_id"],"patterns":{k:v for k,v in n["patterns"].items() if v}})
                if n["target"] and predicate(n):found.append(n)
                elif n["role"] in containers and len(n["path"])<23:pending.append((n["path"],n["runtime"]))
            offset=v["next_offset"]
    return found,{"pages":pages,"skipped":skipped,"nodes":len(sample),"sample":sample[:60]}
def oracle_text(hwnd):
    n=C.c_size_t();buf=C.create_unicode_buffer(4096)
    assert u.SendMessageTimeoutW(hwnd,13,len(buf),C.addressof(buf),3,1000,C.byref(n))
    assert n.value<4095
    return buf.value
def normalize(t):return t.replace("\r\n","\n").replace("\r","\n").rstrip("\n")
def safe_launch(path,args):
    assert path.is_file(),("application unavailable",str(path))
    # Never attach to or terminate an existing unrelated process. The exact
    # launched child must own the observed root; delegated activation fails.
    return subprocess.Popen([str(path),*map(str,args)],stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
def row_result(name,fn):
    start=time.perf_counter_ns();row={"goal":name,"verified":False}
    try:fn(row)
    except Exception as e:row["error"]=repr(e)[:3500]
    finally:row["elapsed_us"]=(time.perf_counter_ns()-start)//1000
    print("UEP_REAL_WORK_TRIAL",json.dumps(row),flush=True)
    return row
def edit_document(row):
    # User-visible real work: produce a document draft in Notepad, using the
    # production scoped launch and typed text mutation. Disk save is NOT scored.
    expected="Daily inventory report\r\nReceived: 17\r\nDispatched: 9\r\nRemaining: 8"
    handle=None
    try:
        with Session() as s:
            launch=s.act({"type":"desktop_launch_scoped","app":"notepad"})
            root=launch["window"];handle=k.OpenProcess(0x100000,False,root["pid"]);assert handle
            obs=s.act({"type":"desktop_edit_controls","window":root})
            candidates=[n for n in obs["controls"] if n["target"]["multiline"]]
            assert len(candidates)==1
            t=candidates[0]["target"];assert oracle_text(t["handle"])==candidates[0]["value"]==""
            result=s.act({"type":"desktop_set_text","target":t,"expected":"","value":expected})
            assert oracle_text(t["handle"])==expected
            row.update(verified=True,scope="actual application document buffer; not saved",trace=s.trace,dispatch_us=result["dispatch_us"])
    finally:
        if handle:
            cleanup=k.WaitForSingleObject(handle,5000)==0;k.CloseHandle(handle)
            row["owned_process_cleanup"]=cleanup
            if not cleanup:row["verified"]=False;row["error"]="owned document process did not exit"
def read_document(row,td,native=False):
    expected="Quarterly stock reconciliation\nOpening units: 120\nReceived: 45\nClosing units: 165"
    path=td/("stock-native.txt" if native else "stock.txt");path.write_text(expected,encoding="utf-8")
    exe=pathlib.Path(os.environ["ProgramFiles"])/"Windows NT"/"Accessories"/"wordpad.exe"
    child=safe_launch(exe,[path])
    try:
        with Session() as s:
            root,creation=root_for(s,child)
            if native:
                result=s.act({"type":"desktop_document_candidates","request":{"window":root,"process_created":creation,"multiline":True}})
                assert result["authorization"]=="proposal_only" and not result["content_read"]
                row["candidate_route"]=result["route"];row["candidate_count"]=result["candidate_count"]
                assert result["candidate_count"]==1 and len(result["candidates"])==1,"ambiguous document control"
                chosen=result["candidates"][0]
                assert chosen["route"]=="native_document","expected supported native document route in this campaign"
                r=s.act({"type":"desktop_native_document_read","target":chosen["target"]})
                assert not r["truncated"] and normalize(r["text"])==normalize(path.read_text(encoding="utf-8")),("native document content mismatch",r)
                row.update(verified=True,scope="actual document source content; native Unicode document route",route=r["adapter"],trace=s.trace)
            else:
                q={"window":root,"process_created":creation,"path":[],"parent_runtime":[],"offset":0,"limit":16}
                result=s.act({"type":"desktop_uia_search","request":{"root":q,"query":{"capability":"read_text"},"max_pages":24,"max_depth":10,"cached":False}})
                row["discovery"]={k:result[k] for k in ("pages","visited_nodes","skipped","identity_skipped","visible_traversal_exhausted","candidate_count","status")}
                matches=[n for n in result["candidates"] if n["role"] in (50004,50030)]
                assert result["visible_traversal_exhausted"] and result["candidate_count"]==result["returned_candidates"] and len(matches)==1,("document candidate count or incomplete search",result["status"],len(matches))
                r=s.act({"type":"desktop_uia_read_pattern","target":matches[0]["target"],"pattern":"text"})
                assert r["provider_pattern"] and not r["state"]["truncated"]
                assert normalize(r["state"]["text"])==normalize(path.read_text(encoding="utf-8")),("source document content mismatch",r["state"])
                row.update(verified=True,scope="actual document source content",route=r["route"],trace=s.trace)
    finally:
        if child.poll() is None:child.terminate();child.wait(timeout=5)
        row["owned_process_cleanup"]=child.poll() is not None
def replace_document(row,td):
    # Disposable plain-text source; explicitly approve full-buffer replacement.
    # No Save command is issued, and the original disk bytes must stay intact.
    original="Inventory pending review"
    value="Inventory checked: 165 units"
    path=td/"replace-stock.txt";path.write_text(original,encoding="utf-8")
    exe=pathlib.Path(os.environ["ProgramFiles"])/"Windows NT"/"Accessories"/"wordpad.exe"
    child=safe_launch(exe,[path])
    try:
        with Session() as s:
            root,creation=root_for(s,child)
            p=s.act({"type":"desktop_document_candidates","request":{"window":root,"process_created":creation,"multiline":True}})
            assert p["candidate_count"]==1 and p["route"]=="native_document"
            t=p["candidates"][0]["target"]
            before=s.act({"type":"desktop_native_document_read","target":t})
            assert not before["truncated"] and before["text"]==original
            result=s.act({"type":"desktop_native_document_replace","target":t,"expected":original,"value":value,"allow_format_loss":True})
            assert oracle_text(t["handle"])==value and path.read_bytes()==original.encode("utf-8")
            assert not result["save_dispatched"] and result["format_loss_authorized"]
            row.update(verified=True,scope="actual WordPad plain-text buffer; original file unchanged",dispatch_us=result["dispatch_us"],prepare_us=result["prepare_us"],verify_us=result["verify_us"],trace=s.trace)
    finally:
        if child.poll() is None:child.terminate();child.wait(timeout=5)
        row["owned_process_cleanup"]=child.poll() is not None
def document_goal(row,td,app):
    # Identical goal interface for both applications. Application-specific
    # launch/setup remains outside the planner, and only known test windows
    # are approved by the oracle. No document is saved.
    original="";desired="Audit complete: 165 units"
    child=None;handle=None;path=None
    try:
        with Session(goals=True) as s:
            if app=="wordpad":
                original="Audit pending"
                path=td/"goal-stock.txt";path.write_text(original,encoding="utf-8")
                child=safe_launch(pathlib.Path(os.environ["ProgramFiles"])/"Windows NT"/"Accessories"/"wordpad.exe",[path])
                root,creation=root_for(s,child)
            else:
                l=s.act({"type":"desktop_launch_scoped","app":"notepad"});root=l["window"];creation=l["process_created"]
                handle=k.OpenProcess(0x100000,False,root["pid"]);assert handle
            scope={"window":root,"process_created":creation,"multiline":True}
            def discover(a,_):
                assert a=={"type":"desktop_document_candidates","request":scope}
            def read(a,obs):
                assert a["type"]=="desktop_native_document_read" and a["target"]["root"]==root
                assert a["target"]==obs[0]["candidates"][0]["target"] and oracle_text(a["target"]["handle"])==original
            def replace(a,obs):
                assert a["type"]=="desktop_native_document_replace" and a["target"]==obs[0]["candidates"][0]["target"]
                assert a["expected"]==original and a["value"]==desired and a["allow_format_loss"]==(app=="wordpad")
            start=time.perf_counter_ns()
            result,obs=s.goal({"request":"document_replace","scope":scope,"value":desired,"allow_format_loss":app=="wordpad"},[discover,read,replace])
            elapsed=(time.perf_counter_ns()-start)//1000
            t=obs[0]["candidates"][0]["target"]
            assert oracle_text(t["handle"])==desired and not result["automatic_approval"]
            if path:assert path.read_bytes()==original.encode("utf-8")
            row.update(verified=True,scope="same observation-driven document goal across native providers; buffer only",goal_us=elapsed,dispatch_us=result["result"]["dispatch_us"],trace=s.trace)
    finally:
        if child is not None:
            if child.poll() is None:child.terminate();child.wait(timeout=5)
            row["owned_process_cleanup"]=child.poll() is not None
        if handle:
            cleanup=k.WaitForSingleObject(handle,5000)==0;k.CloseHandle(handle)
            row["owned_process_cleanup"]=cleanup
            if not cleanup:row["verified"]=False;row["error"]="owned process did not exit"
def inspect_archive(row,td):
    names=["inventory.csv","receipt.txt","summary.md"]
    path=td/"stock-report.zip"
    with zipfile.ZipFile(path,"w") as z:
        for name in names:z.writestr(name,"Disposable inventory data\n")
    exe=pathlib.Path(os.environ["ProgramFiles"])/"7-Zip"/"7zFM.exe"
    child=safe_launch(exe,[path])
    try:
        with Session() as s:
            root,creation=root_for(s,child)
            matches,info=explore(s,root,creation,lambda n:n["role"] in (50007,50024,50029) and n["name"] in names)
            row["discovery"]=info
            observed=sorted(n["name"] for n in matches)
            with zipfile.ZipFile(path) as z:truth=sorted(z.namelist())
            assert observed==truth,("archive inventory mismatch",observed,truth)
            row.update(verified=True,scope="actual archive inventory through desktop UI; no extraction",observed_names=observed,trace=s.trace)
    finally:
        if child.poll() is None:child.terminate();child.wait(timeout=5)
        row["owned_process_cleanup"]=child.poll() is not None
def publish_inventory(row,archive_row,td):
    # The harness plans an output using the observed UI values. The output
    # itself must be created by the production workspace executor, not Python.
    assert archive_row["verified"],"archive observation dependency failed"
    observed=archive_row["observed_names"]
    assert all(isinstance(n,str) and "\n" not in n and "\r" not in n for n in observed)
    def report(names):
        return "# Archive inventory\n\n"+"\n".join("- "+n for n in names)+"\n\nTotal files: "+str(len(names))+"\n"
    requested=report(observed)
    action={"type":"create","path":"archive-inventory.md","text":requested}
    plan={"version":1,"steps":[action]}
    planfile=td/"inventory-plan.json";planfile.write_text(json.dumps(plan),encoding="utf-8")
    root=out.resolve();target=root/"archive-inventory.md";assert not target.exists()
    # Dry-run the exact plan before giving a single approval to the same
    # immutable plan bytes. No generic shell command or cloud model.
    args=[binary,str(root),"--trusted-workspace","--plan",str(planfile)]
    preview=subprocess.run(args,capture_output=True,text=True,encoding="utf-8",timeout=15)
    assert preview.returncode==0,preview.stderr
    assert json.loads(preview.stdout)["plan"]==plan
    frozen=planfile.read_bytes()
    proc=subprocess.run([*args,"--execute"],input="y\n",capture_output=True,text=True,encoding="utf-8",timeout=25)
    assert planfile.read_bytes()==frozen
    assert proc.returncode==0,(proc.stdout,proc.stderr)
    events=[json.loads(l) for l in proc.stdout.splitlines() if l.strip()]
    assert len(events)==2 and events[0]["plan"]==plan and events[1]["ok"] and events[1]["route"]=="filesystem"
    with zipfile.ZipFile(td/"stock-report.zip") as z:truth=sorted(z.namelist())
    assert target.read_bytes()==report(truth).encode("utf-8"),"independent output file mismatch"
    row.update(verified=True,scope="actual UI observation to production-created verified file",output=target.name,bytes=target.stat().st_size,executor_event=events[1])
with tempfile.TemporaryDirectory(prefix="od-real-work-") as d:
    td=pathlib.Path(d)
    rows=[row_result("notepad_prepare_inventory_report",edit_document),row_result("wordpad_read_stock_document",lambda r:read_document(r,td)),row_result("sevenzip_inventory_archive",lambda r:inspect_archive(r,td))]
    rows.append(row_result("archive_inventory_output_file",lambda r:publish_inventory(r,rows[2],td)))
    rows.append(row_result("wordpad_native_read_stock_document",lambda r:read_document(r,td,True)))
    rows.append(row_result("wordpad_replace_plain_text_buffer",lambda r:replace_document(r,td)))
    for app in ("notepad","wordpad"):rows.append(row_result(app+"_structured_document_goal",lambda r:document_goal(r,td,app)))
(out/"trials.json").write_text(json.dumps(rows,indent=2),encoding="utf-8")
summary={"planned":len(rows),"verified":sum(r["verified"] for r in rows),"failed":sum(not r["verified"] for r in rows),"qualification":False,"scope":"real application development tasks; launch setup not scored"}
print("UEP_REAL_WORK_RESULT",json.dumps(summary),flush=True)
(out/"summary.json").write_text(json.dumps(summary,indent=2),encoding="utf-8")
assert all(r["verified"] for r in rows)
