"""Actual production UEP pages and exact path dispatch on randomized native UI.
No full tree scan in the page route. Independent Win32 full-state oracle.
Synthetic development evidence only.
"""
import argparse,ctypes as C,json,math,pathlib,queue,random,subprocess,threading,time
from ctypes import wintypes as W
import os

# This harness answers approvals itself. Plain piped input is refused by default.
os.environ.setdefault("OPENDIVE_SUPERVISED_STDIN", "1")
p=argparse.ArgumentParser();p.add_argument("--virtual-grid",action="store_true");p.add_argument("--binary",required=True);p.add_argument("--fixture",required=True);p.add_argument("--seeds",type=int,default=6);p.add_argument("--patterns-only",action="store_true");p.add_argument("--wpf-provider",action="store_true");p.add_argument("--cache-ab",action="store_true");p.add_argument("--hit-test",action="store_true");p.add_argument("--preview-test",action="store_true");p.add_argument("--visual-delta-test",action="store_true");p.add_argument("--visual-ground-test",action="store_true");p.add_argument("--visual-goal-test",action="store_true");p.add_argument("--visual-client-test",action="store_true");p.add_argument("--visual-watch-test",action="store_true");p.add_argument("--visual-reference-test",action="store_true");p.add_argument("--visual-model-test",action="store_true");p.add_argument("--visual-model-live",action="store_true");p.add_argument("--search-test",action="store_true");p.add_argument("--document-test",action="store_true");p.add_argument("--search-ab",action="store_true");p.add_argument("--goal-test",action="store_true");a=p.parse_args()
assert 1<=a.seeds<=40
binary=str(pathlib.Path(a.binary).resolve());fixture=str(pathlib.Path(a.fixture).resolve())
u=C.WinDLL("user32",use_last_error=True);k=C.WinDLL("kernel32",use_last_error=True)
u.GetWindowThreadProcessId.argtypes=[W.HWND,C.POINTER(W.DWORD)]
u.GetDlgCtrlID.argtypes=[W.HWND];u.GetDlgCtrlID.restype=C.c_int
u.SendMessageTimeoutW.argtypes=[W.HWND,W.UINT,C.c_size_t,C.c_ssize_t,W.UINT,W.UINT,C.POINTER(C.c_size_t)];u.SendMessageTimeoutW.restype=C.c_ssize_t
k.OpenProcess.argtypes=[W.DWORD,W.BOOL,W.DWORD];k.OpenProcess.restype=W.HANDLE
k.GetProcessTimes.argtypes=[W.HANDLE,*([C.POINTER(W.FILETIME)]*4)];k.CloseHandle.argtypes=[W.HANDLE]
CB=C.WINFUNCTYPE(W.BOOL,W.HWND,W.LPARAM);u.EnumChildWindows.argtypes=[W.HWND,CB,W.LPARAM]
class Session:
 def __init__(self,goals=False,visual_model=False,env=None,visual_input=False):self.goals=goals;self.visual_model=visual_model;self.env=env;self.visual_input=visual_input
 def __enter__(self):
  self.p=subprocess.Popen([binary,"desktop-session","--execute","--trusted-desktop-session"]+(["--goals"] if self.goals else [])+(["--visual-model"] if self.visual_model else [])+(["--visual-input"] if self.visual_input else []),env=self.env,stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.DEVNULL,text=True,encoding="utf-8")
  self.q=queue.Queue()
  def pump():
   for l in self.p.stdout:self.q.put(l)
   self.q.put(None)
  threading.Thread(target=pump,daemon=True).start()
  assert self.read()["ready"];self.pid=None;self.seq=0;return self
 def read(self):
  l=self.q.get(timeout=45);assert l is not None,"session ended";return json.loads(l)
 def record_timing(self,action,reply,started):
  # Broker micros includes worker IPC, native preparation, dispatch and
  # verification. Approval-to-reply wall time additionally includes stdin
  # and stdout transport. Neither is the exact dispatch-ack timestamp.
  o=reply.get("observation") or {}
  if "dispatch_us" not in o and reply.get("ok") is True and action["type"]!="desktop_uia_indexed_search":return
  print("UEP_ACTION_TIMING",json.dumps({
   "action":action["type"],"ok":reply.get("ok") is True,"step":reply.get("step"),
   "native_call_us":o.get("dispatch_us"),"native_prepare_us":o.get("prepare_us"),
   "native_verify_us":o.get("verify_us"),"broker_roundtrip_us":reply.get("micros"),
   "approval_to_reply_us":(time.perf_counter_ns()-started)//1000,
   "dispatch_ack_measured":False,"qualification":False
  }),flush=True)
 def act(self,a,deny=False):
  frame={"request":"action","action":a} if self.goals else a
  self.p.stdin.write(json.dumps(frame)+"\n");self.p.stdin.flush();v=self.read();assert v["approval_required"] and v["action"]==a,v
  started=time.perf_counter_ns();self.p.stdin.write("y\n");self.p.stdin.flush();v=self.read()
  self.record_timing(a,v,started)
  if deny:
   assert not v["ok"],("unsafe success",v);return v["error"]
  assert v["ok"],v
  o=v["observation"];self.seq+=1
  if self.pid is None:self.pid=o["worker_pid"]
  assert o["worker_pid"]==self.pid and o["session_action_index"]==self.seq
  return o
 def goal(self,frame,allowed,deny=False):
  assert self.goals
  self.p.stdin.write(json.dumps(frame)+"\n");self.p.stdin.flush();trace=[]
  while True:
   v=self.read()
   if v.get("goal_done"):
    assert v["ok"]!=deny,v
    return v,trace
   assert v["approval_required"] and len(trace)<len(allowed),v
   action=v["action"];check=allowed[len(trace)];check(action)
   started=time.perf_counter_ns();self.p.stdin.write("y\n");self.p.stdin.flush();r=self.read()
   self.record_timing(action,r,started)
   assert r["ok"],r
   o=r["observation"];self.seq+=1
   assert o["worker_pid"]==self.pid and o["session_action_index"]==self.seq
   if action["type"]=="desktop_uia_search":
    print("UEP_GOAL_DISCOVERY_DIAGNOSTIC",json.dumps({k:o.get(k) for k in ("pages","pending_pages","identity_skipped","skipped","depth_limited","sibling_limited","visible_traversal_exhausted","candidate_count","status","observation_us")}),flush=True)
   trace.append(o)
 def __exit__(self,*_):
  self.p.stdin.close()
  try:self.p.wait(timeout=10)
  except subprocess.TimeoutExpired:self.p.kill();self.p.wait(timeout=5);raise
def created(pid):
 h=k.OpenProcess(0x1000,False,pid);assert h
 try:
  t=[W.FILETIME() for _ in range(4)]
  assert k.GetProcessTimes(h,*[C.byref(x) for x in t])
  return t[0].dwHighDateTime<<32|t[0].dwLowDateTime
 finally:k.CloseHandle(h)
def await_fixture_ready(child, expected_windows=1, timeout=5.0):
 # Test setup only: independent native readiness, before any measured
 # production action. No retry of discovery or mutation after dispatch.
 u.EnumWindows.argtypes=[CB,W.LPARAM];u.EnumWindows.restype=W.BOOL
 u.IsWindowVisible.argtypes=[W.HWND];u.IsWindowVisible.restype=W.BOOL
 deadline=time.monotonic()+timeout
 start=time.monotonic()
 while True:
  assert child.poll() is None,("fixture exited before readiness",child.returncode)
  windows=[]
  @CB
  def visit(h,_):
   owner=W.DWORD()
   u.GetWindowThreadProcessId(h,C.byref(owner))
   if owner.value==child.pid and u.IsWindowVisible(h):
    windows.append(h)
   return True
  assert u.EnumWindows(visit,0),"independent window enumeration failed"
  if len(windows)==expected_windows:
   remaining=deadline-time.monotonic()
   if remaining>0:
    responsive=True
    for h in windows:
     remaining=deadline-time.monotonic()
     if remaining<=0:
      responsive=False;break
     result=C.c_size_t()
     if not u.SendMessageTimeoutW(h,0,0,0,3,min(100,max(1,int(remaining*1000))),C.byref(result)):
      responsive=False;break
    if responsive:
     print("UEP_FIXTURE_READY",json.dumps({"windows":len(windows),"setup_ms":round((time.monotonic()-start)*1000,3),"qualification":False}),flush=True)
     return
  assert time.monotonic()<deadline,("fixture readiness timeout",expected_windows,len(windows))
  time.sleep(.02)

def state(root):
 result={}
 @CB
 def visit(h,_):
  id=u.GetDlgCtrlID(h)
  if 1000<=id<1096:
   buf=C.create_unicode_buffer(2050);n=C.c_size_t()
   if u.SendMessageTimeoutW(h,13,len(buf),C.addressof(buf),3,1000,C.byref(n)):
    result[id]=buf.value
  return True
 u.EnumChildWindows(root["handle"],visit,0)
 assert len(result)==96,("native oracle incomplete",len(result));return result
def run(seed):
 child=subprocess.Popen([fixture,str(seed)],stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
 try:
  time.sleep(.25)
  with Session() as s:
   ws=s.act({"type":"desktop_inspect"})["windows"];m=[w for w in ws if w["pid"]==child.pid];assert len(m)==1,m
   root=m[0];creation=created(child.pid);before=state(root);assert set(before.values())=={""}
   pending=[([],[])];nodes=[];pages=0;skipped=0;seen=set()
   while pending:
    path,runtime=pending.pop(0);offset=0
    while offset is not None:
     v=s.act({"type":"desktop_uia_page","request":{"window":root,"process_created":creation,"path":path,"parent_runtime":runtime,"offset":offset,"limit":16}})
     pages+=1;skipped+=v["skipped"];assert not v["budget_exhausted"]
     assert "UEP_PRIVATE_CANARY_9381" not in json.dumps(v),"password data leaked"
     for n in v["nodes"]:
      key=tuple(n["path"]);assert key not in seen,"duplicate page path";seen.add(key);nodes.append(n)
      if n["role"] in (50025,50026,50033,50037,50032,50039):
       pending.append((n["path"],n["runtime"]))
     offset=v["next_offset"]
     assert pages<24,"page exploration budget"
   targets={int(n["automation_id"]):n for n in nodes if n["set_value"] and n["automation_id"].isdigit() and 1000<=int(n["automation_id"])<1096}
   assert len(targets)==96,("incomplete procedural discovery",len(targets),[(n["role"],n["name"],n["automation_id"]) for n in nodes[:12]])
   ids=random.Random(seed).sample(sorted(targets),3);dispatch=[]
   for j,id in enumerate(ids):
    t=targets[id]["target"];value=f"seed-{seed}-goal-{j}"
    v=s.act({"type":"desktop_uia_set_value","target":t,"expected":"","value":value})
    assert v["dispatch_route"]=="win32_edit","standard Edit route missing"
    dispatch.append(v["dispatch_us"]);before[id]=value
    assert state(root)==before,"unexpected native state"
   t=dict(targets[ids[0]]["target"]);t["tree_path"]=targets[ids[1]]["target"]["tree_path"]
   err=s.act({"type":"desktop_uia_set_value","target":t,"expected":before[ids[0]],"value":"UNSAFE"},deny=True)
   assert state(root)==before,"stale path altered state"
   return {"seed":seed,"verified":True,"nodes":len(nodes),"editable_controls":len(targets),"pages":pages,"skipped":skipped,"dispatch_us":dispatch,"stale_path_rejected":True,"error":err}
 finally:
  if child.poll() is None:child.terminate();child.wait(timeout=5)
def graph_test():
 child=subprocess.Popen([fixture,"101 graph"],stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
 try:
  time.sleep(.4)
  with Session() as s:
   v=s.act({"type":"desktop_window_graph"})
   ws=[w for w in v["windows"] if w["window"]["pid"]==child.pid]
   assert len(ws)==2,("expected two same-process windows",len(ws))
   ps=[p for p in v["processes"] if p["pid"]==child.pid];assert len(ps)==1
   assert ps[0]["process_created"]==created(child.pid)
   assert all(w["process_created"]==ps[0]["process_created"] for w in ws)
   root=next(w for w in ws if w["window"]["name"]=="UEP procedural test")
   owned=next(w for w in ws if w["window"]["name"]=="UEP owned secondary window")
   u.GetWindow.argtypes=[W.HWND,W.UINT];u.GetWindow.restype=W.HWND
   assert owned["observed_owner"]==root["window"]["handle"]==u.GetWindow(owned["window"]["handle"],4)
   print("UEP_WINDOW_GRAPH_RESULT",json.dumps({"verified":True,"windows":len(ws),"pinned_processes":len(ps),"owner_verified":True,"observation_us":v["observation_us"],"global_complete":v["graph_complete"]}),flush=True)
   # Native event transport is exercised by a test-owned window event,
   # not a production mutation or a claim of complete UIA event coverage.
   def emit_event():
    time.sleep(.3);n=C.c_size_t()
    u.SendMessageTimeoutW(root["window"]["handle"],0x8000+81,0,0,3,1000,C.byref(n))
   worker=threading.Thread(target=emit_event);worker.start()
   watch=s.act({"type":"desktop_uia_watch","request":{"window":root["window"],"process_created":ps[0]["process_created"],"duration_ms":900}})
   worker.join(timeout=2);assert not worker.is_alive()
   assert watch["seen"]>0 and watch["root_events"]>0 and watch["invalidate"] and not watch["overflow"]
   print("UEP_EVENT_RESULT",json.dumps(watch),flush=True)
 finally:
  if child.poll() is None:child.terminate();child.wait(timeout=5)
def pattern_tests():
    # Independent native Win32 state; not the provider's own UIA readback.
    u.GetDlgItem.argtypes=[W.HWND,C.c_int];u.GetDlgItem.restype=W.HWND
    def native(hwnd,msg):
        n=C.c_size_t();assert hwnd and u.SendMessageTimeoutW(hwnd,msg,0,0,3,1000,C.byref(n));return n.value
    cases=[("range",4001,"range_value",0x400,70),("expand",4002,"expand_collapse",0x157,True),("scroll",4003,"vertical_scroll",0x18E,100.0),("toggle",4004,"toggle",0xF0,True),("select",4003,"select_item",0x188,True)]
    results=[]
    child=subprocess.Popen([fixture,"101 patterns"],stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
    try:
        await_fixture_ready(child)
        with Session() as s:
            ws=s.act({"type":"desktop_inspect"})["windows"];m=[w for w in ws if w["pid"]==child.pid];assert len(m)==1
            root=m[0];q={"window":root,"process_created":created(child.pid),"path":[],"parent_runtime":[],"offset":0,"limit":16}
            query={"capability":"invoke","name":"Apply selection","role_hint":50000}
            v=s.act({"type":"desktop_uia_find_page","request":q,"query":query})
            assert v["status"]=="ambiguous" and v["page_local_top_tie_count"]==2 and v["authorization"]=="proposal_only",v
            query["automation_id"]="4006"
            v=s.act({"type":"desktop_uia_find_page","request":q,"query":query})
            assert v["status"]=="candidate_requires_review" and len(v["candidates"])==1
            assert v["candidates"][0]["target"]["native_handle"]==u.GetDlgItem(root["handle"],4006)
            assert v["authorization"]=="proposal_only" and not v["whole_tree_complete"]
            print("UEP_RESOLVER_NATIVE_RESULT",json.dumps({"ambiguous_tie":True,"exact_id_proposal":True,"auto_dispatch":False}),flush=True)
    finally:
        if child.poll() is None:child.terminate();child.wait(timeout=5)
    for case,id,key,msg,value in cases:
        child=subprocess.Popen([fixture,"101 patterns"],stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
        r={"case":case,"verified":False}
        try:
            await_fixture_ready(child)
            with Session() as s:
                ws=s.act({"type":"desktop_inspect"})["windows"];m=[w for w in ws if w["pid"]==child.pid];assert len(m)==1
                root=m[0];creation=created(child.pid)
                q={"window":root,"process_created":creation,"path":[],"parent_runtime":[],"offset":0,"limit":16}
                nodes=s.act({"type":"desktop_uia_page","request":q})["nodes"]
                h=u.GetDlgItem(root["handle"],id)
                matches=[n for n in nodes if n["target"] and n["target"].get("native_handle")==h]
                assert len(matches)==1,("control identity",id,[(n["role"],n["automation_id"],n["patterns"]) for n in nodes])
                node=matches[0]
                if case=="select":
                    q.update(path=node["path"],parent_runtime=node["runtime"])
                    items=s.act({"type":"desktop_uia_page","request":q})["nodes"]
                    node=next(n for n in items if n["name"]=="Row 1")
                observed=node["patterns"][key];assert observed is not None,("unsupported provider pattern",key)
                expected=observed["value"] if case=="range" else observed
                before=native(h,msg)
                if case=="select":assert before==C.c_size_t(-1).value and expected is False,"native selection precondition"
                else:assert (before==expected if case!="scroll" else before==0),"oracle precondition"
                v=s.act({"type":"desktop_uia_transition","target":node["target"],"change":{"pattern":key,"expected":expected,"value":value}})
                after=native(h,msg)
                assert (after==1 if case=="select" else (after==value if case!="scroll" else after>90)),("native oracle mismatch",after)
                r.update(verified=True,dispatch_us=v["dispatch_us"],before=before,after=after)
                # The old precondition must not authorize the same transition.
                err=s.act({"type":"desktop_uia_transition","target":v["post_target"],"change":{"pattern":key,"expected":expected,"value":value}},deny=True)
                assert native(h,msg)==after,"stale transition changed state";r["stale_denied"]=True
        except Exception as e:r.update(verified=False,error=repr(e))
        finally:
            if child.poll() is None:child.terminate();child.wait(timeout=5)
        results.append(r);print("UEP_PATTERN_TRIAL",json.dumps(r),flush=True)
    print("UEP_PATTERN_RESULT",json.dumps({"planned":len(results),"verified":sum(x["verified"] for x in results),"stale_denials":sum(x.get("stale_denied",False) for x in results)}),flush=True)
    assert all(x["verified"] for x in results)
def read_pattern_tests():
    u.GetDlgItem.argtypes=[W.HWND,C.c_int];u.GetDlgItem.restype=W.HWND
    rows=[]
    for case in ("text","grid","table"):
        child=subprocess.Popen([fixture,"101 patterns"],stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
        row={"case":case,"verified":False}
        try:
            time.sleep(.35)
            with Session() as s:
                ws=s.act({"type":"desktop_inspect"})["windows"];m=[w for w in ws if w["pid"]==child.pid];assert len(m)==1
                root=m[0];q={"window":root,"process_created":created(child.pid),"path":[],"parent_runtime":[],"offset":0,"limit":16}
                nodes=s.act({"type":"desktop_uia_page","request":q})["nodes"]
                hwnd=u.GetDlgItem(root["handle"],4007 if case=="text" else 4008)
                match=[n for n in nodes if n["target"] and n["target"].get("native_handle")==hwnd];assert len(match)==1,("native control not discovered",case)
                n=match[0];provider=n["patterns"][case+"_available"]
                fallback=n["patterns"]["native_text_available" if case=="text" else "native_report_available"]
                assert provider or fallback,("no provider or native read capability",case)
                observed=s.act({"type":"desktop_uia_read_pattern","target":n["target"],"pattern":case})
                result=observed["state"];row.update(route=observed["route"],provider_pattern=observed["provider_pattern"])
                if not observed["provider_pattern"]:assert fallback and observed["route"]==("win32_edit_read" if case=="text" else "win32_report_layout")
                if case=="text":
                    buf=C.create_unicode_buffer(3000);count=C.c_size_t()
                    assert u.SendMessageTimeoutW(hwnd,13,len(buf),C.addressof(buf),3,1000,C.byref(count))
                    assert count.value==2500 and n["value_omitted"] and not n["set_value"]
                    assert result["truncated"] and result["text"]==buf.value[:2048]
                    row.update(verified=True,returned_units=len(result["text"]),native_units=count.value,truncated=True)
                else:
                    def native(h,msg):
                        out=C.c_size_t();assert h and u.SendMessageTimeoutW(h,msg,0,0,3,1000,C.byref(out));return out.value
                    assert result["rows"]==native(hwnd,0x1004)==3
                    assert result["columns"]==native(native(hwnd,0x101F),0x1200)==2
                    if case=="table" and not observed["provider_pattern"]:assert result["native_report_row_layout"] and result["row_or_column_major"] is None
                    row.update(verified=True,state=result)
        except Exception as e:row["error"]=repr(e)
        finally:
            if child.poll() is None:child.terminate();child.wait(timeout=5)
        rows.append(row);print("UEP_READ_TRIAL",json.dumps(row),flush=True)
    print("UEP_READ_RESULT",json.dumps({"planned":len(rows),"verified":sum(r["verified"] for r in rows)}),flush=True)
    assert all(r["verified"] for r in rows)
def wpf_provider_tests():
    import tempfile
    rows=[]
    with tempfile.TemporaryDirectory(prefix="od-wpf-provider-") as directory:
        for case in (("grid_cell",) if a.virtual_grid else ("text","grid","table","grid_item","grid_cell","routed_text")):
            oracle=pathlib.Path(directory)/(case+".json")
            script=pathlib.Path(__file__).resolve().parent/"windows-g2"/"uep_wpf_fixture.ps1"
            child=subprocess.Popen(["powershell.exe","-NoProfile","-NonInteractive","-STA","-File",str(script),"-Oracle",str(oracle)]+(["-Virtual"] if a.virtual_grid else []),stdout=subprocess.DEVNULL,stderr=subprocess.PIPE)
            row={"case":case,"verified":False}
            try:
                deadline=time.monotonic()+30
                while not oracle.exists() and time.monotonic()<deadline and child.poll() is None:time.sleep(.1)
                assert oracle.exists(),"provider fixture readiness unavailable"
                truth=json.loads(oracle.read_text(encoding="utf-8"))
                assert truth["rows"]==(200 if a.virtual_grid else 5) and truth["columns"]==3 and len(truth["text"])>2048,truth
                if a.virtual_grid:assert truth["virtualOffscreen"],"last row already realized"
                with Session() as s:
                    ws=s.act({"type":"desktop_window_graph"})["windows"]
                    roots=[x for x in ws if x["window"]["pid"]==child.pid and x["window"]["name"]=="UEP WPF provider fixture"]
                    assert len(roots)==1,"no unique fixture window"
                    root=roots[0]["window"];creation=created(child.pid)
                    assert creation==roots[0]["process_created"]
                    # Discover from actual paginated ControlView, not a
                    # precomputed runtime path or fabricated UIA target.
                    pending=[([],[])];matches=[];pages=0
                    wanted="uep-document" if case in ("text","routed_text") else "uep-grid"
                    while pending and not matches:
                        path,runtime=pending.pop(0);offset=0
                        while offset is not None:
                            q={"window":root,"process_created":creation,"path":path,"parent_runtime":runtime,"offset":offset,"limit":16}
                            v=s.act({"type":"desktop_uia_page","request":q});pages+=1
                            assert not v["budget_exhausted"] and pages<=24,"provider discovery budget"
                            for n in v["nodes"]:
                                if n["automation_id"]==wanted and n["target"]:matches.append(n)
                                elif n["role"] in (50021,50025,50026,50028,50029,50032,50033,50036,50037,50039):pending.append((n["path"],n["runtime"]))
                            offset=v["next_offset"]
                    assert len(matches)==1,("provider control discovery",wanted,len(matches))
                    node=matches[0]
                    if case=="routed_text":
                        proposed=s.act({"type":"desktop_document_candidates","request":{"window":root,"process_created":creation,"multiline":True}})
                        assert proposed["route"]=="uia_text" and proposed["authorization"]=="proposal_only" and proposed["content_read"] and not proposed["document_content_returned"],proposed["route"]
                        matches=[x for x in proposed["candidates"] if x["target"]==node["target"]]
                        assert len(matches)==1,"router did not return known exact provider document"
                        node=dict(node,target=matches[0]["target"])
                    if case=="text":
                        filtered=s.act({"type":"desktop_uia_observe_role","window":root,"role":50004})
                        edits=filtered["controls"]
                        assert len(edits)==1 and edits[0]["target"]["automation_id"]=="uep-document"
                        assert not s.act({"type":"desktop_uia_observe_role","window":root,"role":50002})["controls"]
                    if case=="grid_item":
                        pending=[(node["path"],node["runtime"])];found=[]
                        while pending and not found:
                            path,runtime=pending.pop(0);offset=0
                            while offset is not None:
                                q={"window":root,"process_created":creation,"path":path,"parent_runtime":runtime,"offset":offset,"limit":16}
                                v=s.act({"type":"desktop_uia_page","request":q});pages+=1
                                assert not v["budget_exhausted"] and pages<=24,"provider discovery budget"
                                for n in v["nodes"]:
                                    if n["target"] and n["patterns"]["grid_item_available"]:found.append(n)
                                    else:pending.append((n["path"],n["runtime"]))
                                offset=v["next_offset"]
                        assert found,"no visible grid item provider"
                        node=found[0]
                    if case=="grid_cell":
                        assert node["patterns"]["grid_available"]
                        index=truth["rows"]-1 if a.virtual_grid else 2
                        kind="desktop_uia_reveal_grid_cell" if a.virtual_grid else "desktop_uia_grid_cell"
                        result=s.act({"type":kind,"target":node["target"],"row":index,"column":0})
                        assert result["viewport_change_allowed"]==a.virtual_grid
                        assert result["authorization"]==("reveal_and_read" if a.virtual_grid else "observation_only") and not result["executable_target"] and result["cell_identity"]=="logical_grid_coordinate"
                        if not result["provider_identity_stable"]:assert result["cell"]["runtime"] is None
                        assert result["cell"]["value"]==truth["cells"][index][0] or result["cell"]["name"]==truth["cells"][index][0],("grid cell content mismatch",result["cell"],truth["cells"][index][0])
                        s.act({"type":kind,"target":node["target"],"row":truth["rows"],"column":0},deny=True)
                        row.update(verified=True,route=kind,coordinate=index,pages=pages,scope="independent application cell content",out_of_bounds_denied=True,provider_identity_stable=result["provider_identity_stable"])
                        continue_case=True
                    else:continue_case=False
                    if not continue_case:
                        pattern="text" if case=="routed_text" else case
                        assert node["patterns"][pattern+"_available"],("provider pattern missing",pattern)
                        result=s.act({"type":"desktop_uia_read_pattern","target":node["target"],"pattern":pattern})
                        assert result["provider_pattern"] and result["route"]=="uia_pattern",result
                        state=result["state"]
                        if case in ("text","routed_text"):
                            assert state["truncated"] and state["text"]==truth["text"][:2048],"provider text mismatch"
                        elif case=="grid_item":
                            # This is a coordinate-bounds check, not independent
                            # evidence of the exact identity of a selected cell.
                            assert 0<=state["row"]<truth["rows"] and 0<=state["column"]<truth["columns"] and state["row_span"]==state["column_span"]==1,state
                        else:
                            assert state["rows"]==truth["rows"] and state["columns"]==truth["columns"],state
                        row.update(verified=True,route=result["route"],pages=pages,scope="coordinate bounds only" if case=="grid_item" else "independent application object state")
            except Exception as e:row["error"]=repr(e)
            finally:
                if child.poll() is None:child.terminate();child.wait(timeout=5)
                if child.stderr:
                    err=child.stderr.read().decode(errors="replace")
                    if err:row["fixture_stderr"]=err[-1000:]
            rows.append(row);print("UEP_WPF_PROVIDER_TRIAL",json.dumps(row),flush=True)
    print("UEP_WPF_PROVIDER_RESULT",json.dumps({"planned":len(rows),"verified":sum(r["verified"] for r in rows)}),flush=True)
    assert all(r["verified"] for r in rows)
def cache_ab():
    rows=[]
    for seed in range(501,501+a.seeds):
        child=subprocess.Popen([fixture,str(seed)],stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
        r={"seed":seed,"verified":False}
        try:
            time.sleep(.3)
            with Session() as s:
                ws=s.act({"type":"desktop_inspect"})["windows"];roots=[w for w in ws if w["pid"]==child.pid];assert len(roots)==1
                root=roots[0];q={"window":root,"process_created":created(child.pid),"path":[],"parent_runtime":[],"offset":0,"limit":16}
                live=[];cached=[]
                # Paired AB/BA order, same immutable fixture, same worker.
                # Compare full node metadata, not only returned node counts.
                for j in range(4):
                    q["offset"]=0 if seed%2==0 else 16*(j%4)
                    order=["desktop_uia_page","desktop_uia_cached_page"]
                    if (seed+j)%2:order.reverse()
                    results={}
                    for kind in order:results[kind]=s.act({"type":kind,"request":q})
                    x=results["desktop_uia_page"];y=results["desktop_uia_cached_page"]
                    for key in ("nodes","skipped","identity_skipped","parent_runtime","parent_name","next_offset","siblings_complete","budget_exhausted"):
                        assert x[key]==y[key],("cache divergence",key)
                    assert "UEP_PRIVATE_CANARY_9381" not in json.dumps(y)
                    live.append(x["observation_us"]);cached.append(y["observation_us"])
                assert set(state(root).values())=={""},"observation mutated native state"
                r.update(verified=True,live_us=live,cached_us=cached)
        except Exception as exc:r["error"]=repr(exc)
        finally:
            if child.poll() is None:child.terminate();child.wait(timeout=5)
        rows.append(r);print("UEP_CACHE_AB_TRIAL",json.dumps(r),flush=True)
    import statistics
    live=[x for r in rows if r["verified"] for x in r["live_us"]];cached=[x for r in rows if r["verified"] for x in r["cached_us"]]
    print("UEP_CACHE_AB_RESULT",json.dumps({"planned":len(rows),"verified":sum(r["verified"] for r in rows),"matched_pairs":len(live),"live_median_us":statistics.median(live) if live else None,"cached_median_us":statistics.median(cached) if cached else None,"live_p95_us":sorted(live)[math.ceil(.95*len(live))-1] if live else None,"cached_p95_us":sorted(cached)[math.ceil(.95*len(cached))-1] if cached else None,"default_changed":False}),flush=True)
    assert all(r["verified"] for r in rows)
def hit_test():
    import os
    u.GetForegroundWindow.restype=W.HWND
    u.SetForegroundWindow.argtypes=[W.HWND];u.SetForegroundWindow.restype=W.BOOL
    u.GetWindowRect.argtypes=[W.HWND,C.POINTER(W.RECT)]
    u.GetWindowRect.restype=W.BOOL
    u.SetThreadDpiAwarenessContext.argtypes=[W.HANDLE];u.SetThreadDpiAwarenessContext.restype=W.HANDLE
    old=u.SetThreadDpiAwarenessContext(C.c_void_p(-4));assert old
    rows=[]
    try:
        # Each denial uses its own session because a refusal terminates a plan.
        for case in ("correct","wrong_control","outside_root","stale_runtime"):
            child=subprocess.Popen([fixture,"101"],stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
            r={"case":case,"verified":False}
            try:
                time.sleep(.4)
                with Session() as s:
                    roots=[w for w in s.act({"type":"desktop_inspect"})["windows"] if w["pid"]==child.pid];assert len(roots)==1
                    root=roots[0]
                    if u.GetForegroundWindow()!=root["handle"] and os.environ.get("GITHUB_ACTIONS")=="true" and os.environ.get("OPENDIVE_HIT_TEST_DISPOSABLE")=="1":
                        # Explicitly disposable CI, exact test-owned window only.
                        u.SetForegroundWindow(root["handle"]);time.sleep(.2)
                    assert u.GetForegroundWindow()==root["handle"],"test-owned root not foreground; no focus takeover"
                    q={"window":root,"process_created":created(child.pid),"path":[],"parent_runtime":[],"offset":0,"limit":16}
                    nodes=s.act({"type":"desktop_uia_page","request":q})["nodes"]
                    controls=[n["target"] for n in nodes if n["set_value"] and n["target"].get("native_handle")]
                    assert len(controls)>=2
                    target=dict(controls[0])
                    def center(hwnd):
                        rect=W.RECT();assert u.GetWindowRect(hwnd,C.byref(rect));return ((rect.left+rect.right)//2,(rect.top+rect.bottom)//2)
                    x,y=center(target["native_handle"])
                    if case=="wrong_control":x,y=center(controls[1]["native_handle"])
                    if case=="outside_root":x,y=-131000,-131000
                    if case=="stale_runtime":target["runtime"]=list(target["runtime"]);target["runtime"][-1]^=1
                    before=state(root)
                    request={"type":"desktop_uia_hit","target":target,"x":x,"y":y}
                    if case=="correct":
                        v=s.act(request);assert v["authorization"]=="observation_only" and not v["input_dispatched"]
                        r["observation_us"]=v["observation_us"]
                    else:r["denial"]=s.act(request,deny=True)
                    assert state(root)==before
                    r["verified"]=True
            except Exception as exc:r["error"]=repr(exc)
            finally:
                if child.poll() is None:child.terminate();child.wait(timeout=5)
            rows.append(r);print("UEP_HIT_TRIAL",json.dumps(r),flush=True)
    finally:u.SetThreadDpiAwarenessContext(old)
    print("UEP_HIT_RESULT",json.dumps({"planned":len(rows),"verified":sum(r["verified"] for r in rows),"input_dispatched":False}),flush=True)
    assert all(r["verified"] for r in rows)
def preview_test():
    import os,hashlib
    assert os.environ.get("GITHUB_ACTIONS")=="true" and os.environ.get("OPENDIVE_HIT_TEST_DISPOSABLE")=="1","preview campaign only on disposable CI"
    u.GetForegroundWindow.restype=W.HWND
    u.SetForegroundWindow.argtypes=[W.HWND];u.SetForegroundWindow.restype=W.BOOL
    rows=[]
    for case in ("positive","protected","stale_process"):
        child=subprocess.Popen([fixture,"101 preview"+(" protected" if case=="protected" else "")],stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
        r={"case":case,"verified":False}
        try:
            time.sleep(.4)
            with Session() as s:
                roots=[w for w in s.act({"type":"desktop_inspect"})["windows"] if w["pid"]==child.pid];assert len(roots)==1
                root=roots[0]
                if u.GetForegroundWindow()!=root["handle"]:u.SetForegroundWindow(root["handle"]);time.sleep(.2)
                assert u.GetForegroundWindow()==root["handle"],"test window not foreground"
                req={"window":root,"process_created":created(child.pid),"max_edge":192}
                if case=="stale_process":req["process_created"]+=1
                action={"type":"desktop_window_preview","request":req}
                if case=="positive":
                    v=s.act(action);pixels=bytes.fromhex(v["pixels"]);w,h=v["width"],v["height"]
                    assert len(pixels)==w*h*3 and hashlib.sha256(pixels).hexdigest()==v["sha256"]
                    expected=[(220,30,40),(30,200,70),(20,80,220),(240,210,30)]
                    coords=[(w//4,h//4),(w*3//4,h//4),(w//4,h*3//4),(w*3//4,h*3//4)]
                    observed=[tuple(pixels[(y*w+x)*3:(y*w+x)*3+3]) for x,y in coords]
                    assert observed==expected,("preview pixel oracle mismatch",observed)
                    assert v["capture_scope"]=="approved_client_window_only" and not v["input_dispatched"]
                    r.update(width=w,height=h,observation_us=v["observation_us"],color_oracle_verified=True)
                else:
                    err=s.act(action,deny=True)
                    assert ("protected or unverified capture policy" in err if case=="protected" else "stale preview process" in err),err
                    r["denial"]=err
                r["verified"]=True
        except Exception as exc:r["error"]=repr(exc)[:2000]
        finally:
            if child.poll() is None:child.terminate();child.wait(timeout=5)
        rows.append(r);print("UEP_PREVIEW_TRIAL",json.dumps(r),flush=True)
    print("UEP_PREVIEW_RESULT",json.dumps({"planned":len(rows),"verified":sum(r["verified"] for r in rows)}),flush=True)
    assert all(r["verified"] for r in rows)
def visual_model_test(live=False):
    import os
    assert os.environ.get("GITHUB_ACTIONS")=="true" and os.environ.get("OPENDIVE_HIT_TEST_DISPOSABLE")=="1"
    if live:assert os.environ.get("OPENDIVE_API_KEY"),"live synthetic vision test requires separately provisioned API key"
    env=dict(os.environ)
    if not live:env.pop("OPENDIVE_API_KEY",None)
    env["OPENDIVE_VISION_MODEL"]="gpt-6-luna"
    u.GetForegroundWindow.restype=W.HWND
    u.SetForegroundWindow.argtypes=[W.HWND];u.SetForegroundWindow.restype=W.BOOL
    rows=[]
    for seed,case in enumerate(("live",)*3 if live else ("no_opt_in","capture_declined","upload_declined","missing_key","protected"),2001):
        child=subprocess.Popen([fixture,str(seed),"grounding",case],stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
        row={"case":case,"seed":seed,"verified":False,"live_inference":live,"qualification":False}
        try:
            time.sleep(.5)
            with Session(goals=True,visual_model=case!="no_opt_in",env=env) as s:
                root=next(w for w in s.act({"type":"desktop_inspect"})["windows"] if w["pid"]==child.pid)
                if u.GetForegroundWindow()!=root["handle"]:u.SetForegroundWindow(root["handle"]);time.sleep(.2)
                assert u.GetForegroundWindow()==root["handle"]
                req={"request":"visual_model","request":{"capture":{"window":root,"process_created":created(child.pid)},"query":"Locate the custom-drawn Export label near the top of this synthetic test window."}}
                # The protocol uses a distinct request tag and body field.
                req={"request":"visual_model","ground":req["request"]}
                def send(v):s.p.stdin.write(v+"\n");s.p.stdin.flush()
                send(json.dumps(req));v=s.read()
                if case=="no_opt_in":
                    assert v["goal_done"] and not v["ok"] and "not enabled" in v["error"],v
                else:
                    assert v["approval_required"] and v["action"]["type"]=="desktop_visual_model_image",v
                    send("n" if case=="capture_declined" else "y")
                    v=s.read()
                    if case=="capture_declined":
                        assert v["goal_done"] and not v["ok"] and "action declined" in v["error"],v
                    elif case=="protected":
                        assert not v["ok"] and "protected or unverified capture policy" in v["error"],v
                        done=s.read();assert done["goal_done"] and not done["ok"],done
                    else:
                        assert v["ok"] and "image" not in v["observation"],v
                        upload=s.read()
                        assert upload["approval_required"] and upload["kind"]=="visual_model_upload" and upload["model"]=="gpt-6-luna",upload
                        assert upload["encoded_bytes"]>0 and len(upload["image_sha256_base64"])==64 and "image" not in upload,upload
                        send("n" if case=="upload_declined" else "y")
                        done=s.read();assert done["goal_done"],done
                        if case=="upload_declined":assert not done["ok"] and "upload declined" in done["error"],done
                        elif case=="missing_key":assert not done["ok"] and "API key not configured" in done["error"],done
                        else:
                            assert done["ok"],done
                            result=done["observation"]
                            assert not result["input_dispatched"] and not result["executable_target"] and not result["task_outcome_verified"],result
                            box=result["candidate_frame_box"];assert box is not None,result
                            x=80+(seed%5)*37
                            cx=box["x"]+box["width"]/2;cy=box["y"]+box["height"]/2
                            assert x<=cx<=x+180 and 60<=cy<=110,("model target center outside rendered label",box,x)
                            row.update(inference_us=result["inference_us"],input_tokens=result["input_tokens"],output_tokens=result["output_tokens"])
                n=C.c_size_t();assert u.SendMessageTimeoutW(root["handle"],0x8000+83,0,0,3,1000,C.byref(n)) and n.value==1,"unexpected click"
                row["verified"]=True
        except Exception as e:row["error"]=repr(e)[:1200]
        finally:
            if child.poll() is None:child.terminate();child.wait(timeout=5)
        rows.append(row);print("G4_MODEL_TRIAL",json.dumps(row),flush=True)
    print("G4_MODEL_RESULT",json.dumps({"planned":len(rows),"verified":sum(r["verified"] for r in rows),"live_inference":live,"qualification":False}),flush=True)
    assert all(r["verified"] for r in rows)

def visual_reference_test():
    import os
    assert os.environ.get("GITHUB_ACTIONS")=="true" and os.environ.get("OPENDIVE_HIT_TEST_DISPOSABLE")=="1"
    u.GetForegroundWindow.restype=W.HWND
    u.SetForegroundWindow.argtypes=[W.HWND];u.SetForegroundWindow.restype=W.BOOL
    rows=[]
    for seed,case in enumerate(("unique","duplicate","missing","cropped","protected","stale"),1901):
        child=subprocess.Popen([fixture,str(seed),"visualreference",case],stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
        row={"case":case,"verified":False,"qualification":False}
        try:
            time.sleep(.5)
            with Session() as s:
                root=next(w for w in s.act({"type":"desktop_inspect"})["windows"] if w["pid"]==child.pid)
                if u.GetForegroundWindow()!=root["handle"]:u.SetForegroundWindow(root["handle"]);time.sleep(.2)
                assert u.GetForegroundWindow()==root["handle"]
                # Independent reference bytes, not obtained from OpenDive.
                template=bytes(c for k in range(256) for c in ((k*17+seed*13)%251,(k*31+seed*7)%251,(k*47+seed*3)%251))
                x=64+(seed%7)*48;y=64+(seed%5)*32
                req={"window":root,"process_created":created(child.pid),"width":16,"height":16,"rgb_hex":template.hex()}
                if case=="cropped":req["region"]={"x":x-8,"y":y-8,"width":32,"height":32}
                if case=="stale":req["process_created"]+=1
                action={"type":"desktop_visual_reference","request":req}
                if case in ("protected","stale"):
                    error=s.act(action,deny=True)
                    assert ("protected or unverified capture policy" if case=="protected" else "stale reference process") in error,error
                    row["denial"]=error
                else:
                    v=s.act(action)
                    expected=[] if case=="missing" else [{"x":x,"y":y,"width":16,"height":16}]
                    if case=="duplicate":expected.append({"x":x+300,"y":y+120,"width":16,"height":16})
                    assert v["candidates"]==expected,v
                    assert v["status"]==("reference_not_found" if not expected else "ambiguous" if len(expected)>1 else "unique_reference_requires_review")
                    assert v["authorization"]=="proposal_only" and not v["input_dispatched"] and not v["executable_target"] and not v["semantic_identity_verified"] and not v["global_uniqueness_verified"]
                    assert v["whole_frame_examined"]==(case!="cropped")
                    assert "pixels" not in v and v["raw_frame_files_retained"]==0
                    row.update(candidates=len(expected),capture_us=v["capture_us"],perception_us=v["perception_us"],observation_us=v["observation_us"])
                row["verified"]=True
        except Exception as e:row["error"]=repr(e)[:2000]
        finally:
            if child.poll() is None:child.terminate();child.wait(timeout=5)
        rows.append(row);print("G4_REFERENCE_TRIAL",json.dumps(row),flush=True)
    print("G4_REFERENCE_RESULT",json.dumps({"planned":len(rows),"verified":sum(r["verified"] for r in rows),"qualification":False,"semantic_model":False}),flush=True)
    assert all(r["verified"] for r in rows)

def visual_watch_test():
    import os
    assert os.environ.get("GITHUB_ACTIONS")=="true" and os.environ.get("OPENDIVE_HIT_TEST_DISPOSABLE")=="1"
    u.GetForegroundWindow.restype=W.HWND
    u.SetForegroundWindow.argtypes=[W.HWND];u.SetForegroundWindow.restype=W.BOOL
    rows=[]
    for seed,case in enumerate(("quiet","changing","protected","revoked","stale"),1801):
        child=subprocess.Popen([fixture,str(seed),"visualwatch",case],stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
        row={"case":case,"verified":False,"qualification":False}
        thread=None;errors=[]
        try:
            time.sleep(.5)
            with Session() as s:
                root=next(w for w in s.act({"type":"desktop_inspect"})["windows"] if w["pid"]==child.pid)
                if u.GetForegroundWindow()!=root["handle"]:u.SetForegroundWindow(root["handle"]);time.sleep(.2)
                assert u.GetForegroundWindow()==root["handle"]
                def signal(code):
                    n=C.c_size_t()
                    assert u.SendMessageTimeoutW(root["handle"],0x8000+code,0,0,3,1000,C.byref(n)),"fixture oracle message failed"
                    return n.value
                assert signal(86)==1
                req={"window":root,"process_created":created(child.pid),"duration_ms":1800}
                if case=="stale":req["process_created"]+=1
                if case in ("changing","revoked"):
                    def producer():
                        try:
                            # Delay to allow initial frame; each change persists
                            # 220 ms, deliberately longer than a frame interval.
                            time.sleep(.45)
                            if case=="revoked":assert signal(87)==1
                            else:
                                for i in range(4):
                                    assert signal(85)==i+1
                                    time.sleep(.22)
                        except Exception as e:errors.append(repr(e))
                    thread=threading.Thread(target=producer);thread.start()
                action={"type":"desktop_visual_watch","request":req}
                if case in ("protected","revoked","stale"):
                    err=s.act(action,deny=True)
                    expected="stale visual watch process" if case=="stale" else "protected or unverified capture policy"
                    assert expected in err,err
                    row["denial"]=err
                else:
                    v=s.act(action)
                    assert v["authorization"]=="observation_only" and not v["input_dispatched"] and not v["qualification"]
                    assert v["raw_frame_files_retained"]==0 and v["transient_changes_between_samples_unobserved"]
                    assert "pixels" not in v and v["frames"]>=1
                    assert (v["source"]["width"],v["source"]["height"])==(960,544),v["source"]
                    if case=="quiet":
                        assert v["changed_regions"]==[] and v["changed_transitions"]==0 and v["suggested_perception_region"] is None,v
                        assert signal(86)==1
                    else:
                        assert v["changed_regions"]==[{"x":64+(seed%7)*32,"y":96+(seed%3)*32,"width":32,"height":32}],v
                        assert signal(86)==5 and v["changed_transitions"]>=1,v
                        r=v["suggested_perception_region"];assert r=={"x":64+(seed%7)*32-48,"y":96+(seed%3)*32-48,"width":128,"height":128},r
                    row.update({k:v[k] for k in ("frames","changed_transitions","changed_regions","consumed_fps","delta_p95_us","readback_p95_us","duration_us")})
                    if case=="changing":row["fixture_transitions"]=4
                if thread:thread.join(timeout=5);assert not thread.is_alive() and not errors,errors
                row["verified"]=True
        except Exception as e:row["error"]=repr(e)[:2500]
        finally:
            if thread:thread.join(timeout=5)
            if child.poll() is None:child.terminate();child.wait(timeout=5)
        rows.append(row);print("G4_WATCH_TRIAL",json.dumps(row),flush=True)
    print("G4_WATCH_RESULT",json.dumps({"planned":len(rows),"verified":sum(r["verified"] for r in rows),"qualification":False}),flush=True)
    assert all(r["verified"] for r in rows)

def visual_ground_test():
    import os
    assert os.environ.get("GITHUB_ACTIONS")=="true" and os.environ.get("OPENDIVE_HIT_TEST_DISPOSABLE")=="1"
    u.GetForegroundWindow.restype=W.HWND
    u.SetForegroundWindow.argtypes=[W.HWND];u.SetForegroundWindow.restype=W.BOOL
    u.GetWindowRect.argtypes=[W.HWND,C.POINTER(W.RECT)];u.GetWindowRect.restype=W.BOOL
    u.ClientToScreen.argtypes=[W.HWND,C.POINTER(W.POINT)];u.ClientToScreen.restype=W.BOOL
    u.SetThreadDpiAwarenessContext.argtypes=[W.HANDLE];u.SetThreadDpiAwarenessContext.restype=W.HANDLE
    old=u.SetThreadDpiAwarenessContext(C.c_void_p(-4));assert old
    rows=[]
    try:
        for seed,case in enumerate(("unique","duplicate","missing","native_fusion","wrong_native","protected","stale_process","prepared"),1701):
            child=subprocess.Popen([fixture,str(seed),"grounding",case],stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
            row={"case":case,"verified":False,"qualification":False}
            try:
                time.sleep(.5)
                with Session() as s:
                    root=next(w for w in s.act({"type":"desktop_inspect"})["windows"] if w["pid"]==child.pid)
                    if u.GetForegroundWindow()!=root["handle"]:u.SetForegroundWindow(root["handle"]);time.sleep(.2)
                    assert u.GetForegroundWindow()==root["handle"]
                    def untouched():
                        n=C.c_size_t()
                        assert u.SendMessageTimeoutW(root["handle"],0x8000+83,0,0,3,1000,C.byref(n)) and n.value==1,"unexpected native click"
                    untouched()
                    pos=C.c_size_t()
                    assert u.SendMessageTimeoutW(root["handle"],0x8000+84,0,0,3,1000,C.byref(pos))
                    assert pos.value==81+(seed%5)*37,("fixture seed mismatch",seed,pos.value)
                    row["fixture_x"]=pos.value-1
                    creation=created(child.pid)
                    req={"window":root,"process_created":creation,"query":"Absent" if case=="missing" else "Export"}
                    if case=="stale_process":req["process_created"]+=1
                    target=None
                    if case in ("native_fusion","wrong_native"):
                        q={"window":root,"process_created":creation,"path":[],"parent_runtime":[],"offset":0,"limit":16}
                        nodes=s.act({"type":"desktop_uia_page","request":q})["nodes"]
                        expected_id=4201 if case=="native_fusion" else 4202
                        target=next(n["target"] for n in nodes if n.get("target") and n["target"].get("native_handle") and u.GetDlgCtrlID(n["target"]["native_handle"])==expected_id)
                        req["query"]="Apply";req["native_target"]=target
                    action={"type":"desktop_visual_ground","request":req}
                    if case=="prepared":
                        prepared=s.act({"type":"desktop_visual_prepare"})
                        assert prepared["synthetic_image_only"] and not prepared["desktop_pixels_read"] and not prepared["input_dispatched"]
                        row["prepare_us"]=prepared["observation_us"]
                    if case in ("wrong_native","protected","stale_process"):
                        error=s.act(action,deny=True)
                        expected={"wrong_native":"UIA hit verification","protected":"protected or unverified capture policy","stale_process":"stale visual process"}[case]
                        assert expected in error,error
                        row["denial"]=error
                    else:
                        v=s.act(action)
                        assert v["authorization"]=="proposal_only" and not v["input_dispatched"] and not v["executable_target"] and not v["transcript_returned"]
                        assert "pixels" not in v and "words" not in v and not v["qualification"]
                        n={"unique":1,"duplicate":2,"missing":0,"native_fusion":1,"prepared":1}[case]
                        assert len(v["candidates"])==n,(case,v["status"],len(v["candidates"]))
                        assert v["native_hit_verified"]==(case=="native_fusion")
                        if case=="native_fusion":
                            rect=W.RECT();assert u.GetWindowRect(target["native_handle"],C.byref(rect))
                            pt=v["physical_point"];assert rect.left<=pt["x"]<rect.right and rect.top<=pt["y"]<rect.bottom
                        elif n:
                            origin=W.POINT(0,0);assert u.ClientToScreen(root["handle"],C.byref(origin))
                            x=row["fixture_x"]
                            expected_y=[60] if n==1 else [60,120]
                            centers=sorted((v["source"]["x"]+b["x"]+b["width"]//2,v["source"]["y"]+b["y"]+b["height"]//2) for b in v["candidates"])
                            centers.sort(key=lambda pt:pt[1])
                            row["observed_centers"]=centers
                            for (cx,cy),y in zip(centers,expected_y):
                                assert origin.x+x<=cx<=origin.x+x+180 and origin.y+y<=cy<=origin.y+y+50,(cx,cy,origin.x,origin.y,x,y)
                            assert (v["physical_point"] is not None)==(n==1)
                            if case=="duplicate":
                                crop={"x":x-16,"y":48,"width":200,"height":72}
                                selected=s.act({"type":"desktop_visual_ground","request":dict(req,region=crop)})
                                assert selected["status"]=="unique_in_region_requires_review" and len(selected["candidates"])==1
                                assert not selected["whole_frame_examined"] and not selected["global_uniqueness_verified"] and selected["observed_region"]==crop
                                pt=selected["physical_point"]
                                assert origin.x+x<=pt["x"]<=origin.x+x+180 and origin.y+60<=pt["y"]<=origin.y+110
                                row["selective_perception_us"]=selected["perception_us"]
                                row["selective_pixels"]=crop["width"]*crop["height"]
                        else:assert v["physical_point"] is None
                        row.update(candidates=n,capture_us=v["capture_us"],perception_us=v["perception_us"],observation_us=v["observation_us"])
                        assert v["graphics_reused"]==(case=="prepared") and v["ocr_reused"]==(case=="prepared"),"unexpected resource reuse flags"
                        if case=="prepared":
                            row["prepare_plus_first_observation_us"]=row["prepare_us"]+v["observation_us"]
                        if case=="unique":
                            # Each request gets separate consent, a new capture
                            # session and a fresh frame; only device/OCR reused.
                            warm=[]
                            for _ in range(10):
                                again=s.act(action)
                                assert again["graphics_reused"] and again["ocr_reused"]
                                assert again["status"]=="unique_proposal_requires_review" and len(again["candidates"])==1
                                assert not again["input_dispatched"] and not again["executable_target"] and not again["transcript_returned"]
                                pt=again["physical_point"]
                                assert origin.x+x<=pt["x"]<=origin.x+x+180 and origin.y+60<=pt["y"]<=origin.y+110
                                untouched()
                                warm.append({"capture_us":again["capture_us"],"perception_us":again["perception_us"],"observation_us":again["observation_us"]})
                            row["warm_samples"]=warm
                            print("G4_SCOPED_WARM_COMPONENT",json.dumps({"samples":len(warm),"cold_perception_us":v["perception_us"],"warm_perception_median_us":sorted(t["perception_us"] for t in warm)[len(warm)//2],"warm_capture_median_us":sorted(t["capture_us"] for t in warm)[len(warm)//2],"warm_observation_max_us":max(t["observation_us"] for t in warm),"qualification":False}),flush=True)
                    untouched();row["verified"]=True
            except Exception as e:row["error"]=repr(e)[:2000]
            finally:
                if child.poll() is None:child.terminate();child.wait(timeout=5)
            rows.append(row);print("G4_SCOPED_GROUND_TRIAL",json.dumps(row),flush=True)
    finally:u.SetThreadDpiAwarenessContext(old)
    print("G4_SCOPED_GROUND_RESULT",json.dumps({"planned":len(rows),"verified":sum(r["verified"] for r in rows),"qualification":False}),flush=True)
    assert all(r["verified"] for r in rows)

def visual_delta_test():
    import os
    assert os.environ.get("GITHUB_ACTIONS")=="true" and os.environ.get("OPENDIVE_HIT_TEST_DISPOSABLE")=="1"
    u.GetForegroundWindow.restype=W.HWND
    u.SetForegroundWindow.argtypes=[W.HWND];u.SetForegroundWindow.restype=W.BOOL
    rows=[]
    for seed in (1601,1602,1603):
        child=subprocess.Popen([fixture,f"{seed} preview"],stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
        row={"seed":seed,"verified":False,"qualification":False}
        try:
            time.sleep(.4)
            with Session() as s:
                root=next(w for w in s.act({"type":"desktop_inspect"})["windows"] if w["pid"]==child.pid)
                if u.GetForegroundWindow()!=root["handle"]:u.SetForegroundWindow(root["handle"]);time.sleep(.2)
                assert u.GetForegroundWindow()==root["handle"]
                req={"window":root,"process_created":created(child.pid),"max_edge":192}
                action={"type":"desktop_visual_delta","request":req}
                def check(v):
                    assert v["authorization"]=="observation_only" and not v["input_dispatched"]
                    assert "pixels" not in v and not v["qualification"]
                first=s.act(action);check(first)
                assert first["baseline_reset"] and first["changed_regions"] is None
                same=s.act(action);check(same)
                assert not same["baseline_reset"] and same["changed_regions"]==[]
                # Test fixture only: independent application-side change.
                n=C.c_size_t()
                assert u.SendMessageTimeoutW(root["handle"],0x8000+82,0,0,3,1000,C.byref(n)) and n.value==1
                changed=s.act(action);check(changed)
                assert not changed["baseline_reset"]
                # Independent geometry oracle: derive affected sampled pixels
                # from the renderer's source midpoint and scaling, then tiles.
                w,h=changed["width"],changed["height"]
                sw,sh=changed["source"]["width"],changed["source"]["height"]
                expected={(x//32,y//32) for y in range(h) for x in range(w) if x*sw//w<sw//2 and y*sh//h<sh//2}
                actual={(r["x"]//32,r["y"]//32) for r in changed["changed_regions"]}
                assert actual==expected,(actual,expected)
                stable=s.act(action);check(stable)
                assert stable["changed_regions"]==[]
                # A changed capture resolution is a new baseline, not an
                # assertion that the old and new frames are comparable.
                reset=s.act({"type":"desktop_visual_delta","request":dict(req,max_edge=128)});check(reset)
                assert reset["baseline_reset"] and reset["changed_regions"] is None
                row.update(verified=True,changed_tiles=len(actual),capture_us=changed["capture_us"],delta_us=changed["changed_region_us"])
        except Exception as e:row["error"]=repr(e)[:2000]
        finally:
            if child.poll() is None:child.terminate();child.wait(timeout=5)
        rows.append(row);print("G4_NATIVE_DELTA_TRIAL",json.dumps(row),flush=True)
    print("G4_NATIVE_DELTA_RESULT",json.dumps({"planned":len(rows),"verified":sum(r["verified"] for r in rows),"qualification":False}),flush=True)
    assert all(r["verified"] for r in rows)

def search_test():
    rows=[]
    for seed in range(601,607):
        child=subprocess.Popen([fixture,str(seed)],stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
        r={"seed":seed,"verified":False}
        try:
            time.sleep(.3)
            with Session() as s:
                roots=[w for w in s.act({"type":"desktop_inspect"})["windows"] if w["pid"]==child.pid];assert len(roots)==1
                root=roots[0];before=state(root);expected_id=random.Random(seed).choice(sorted(before))
                q={"window":root,"process_created":created(child.pid),"path":[],"parent_runtime":[],"offset":0,"limit":16}
                req={"root":q,"query":{"capability":"set_value","automation_id":str(expected_id)},"max_pages":24,"max_depth":8,"cached":False}
                v=s.act({"type":"desktop_uia_search","request":req})
                assert v["authorization"]=="proposal_only" and not v["whole_tree_complete"]
                assert v["visible_traversal_exhausted"] and v["candidate_count"]==1,("search incomplete or ambiguous",v)
                assert "UEP_PRIVATE_CANARY_9381" not in json.dumps(v)
                t=v["candidates"][0]["target"];assert u.GetDlgCtrlID(t["native_handle"])==expected_id
                # Approval is separate from search. Verify all 96 controls.
                value="search result "+str(seed)
                mutation=s.act({"type":"desktop_uia_set_value","target":t,"expected":"","value":value})
                before[expected_id]=value;assert state(root)==before
                req["max_pages"]=1
                limited=s.act({"type":"desktop_uia_search","request":req})
                assert not limited["whole_tree_complete"] and not limited["visible_traversal_exhausted"] and limited["pending_pages"]>0
                r.update(verified=True,pages=v["pages"],nodes=v["visited_nodes"],search_us=v["observation_us"],dispatch_us=mutation["dispatch_us"],budget_incomplete=True)
        except Exception as exc:r["error"]=repr(exc)[:3000]
        finally:
            if child.poll() is None:child.terminate();child.wait(timeout=5)
        rows.append(r);print("UEP_SEARCH_TRIAL",json.dumps(r),flush=True)
    print("UEP_SEARCH_RESULT",json.dumps({"planned":len(rows),"verified":sum(r["verified"] for r in rows)}),flush=True)
    assert all(r["verified"] for r in rows)
def document_test():
    rows=[]
    for case in ("classic_prefix","password_denial","stale_process","replace","replace_stale_value"):
        child=subprocess.Popen([fixture,"101 patterns" if case=="classic_prefix" else "101"],stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
        r={"case":case,"verified":False}
        try:
            time.sleep(.3)
            with Session() as s:
                roots=[w for w in s.act({"type":"desktop_inspect"})["windows"] if w["pid"]==child.pid];assert len(roots)==1
                root=roots[0];v=s.act({"type":"desktop_native_document_controls","window":root});assert not v["content_read"]
                controls=v["controls"]
                if case=="classic_prefix":
                    t=next(n for n in controls if n["control_id"]==4007)
                    routed=s.act({"type":"desktop_document_candidates","request":{"window":root,"process_created":created(child.pid),"multiline":True}})
                    assert routed["route"]=="native_document" and routed["authorization"]=="proposal_only" and routed["candidate_count"]==1 and routed["candidates"][0]["target"]==t and not routed["content_read"]
                    out=s.act({"type":"desktop_native_document_read","target":t})
                    buf=C.create_unicode_buffer(3000);n=C.c_size_t()
                    assert u.SendMessageTimeoutW(t["handle"],13,len(buf),C.addressof(buf),3,1000,C.byref(n))
                    assert n.value==2500 and out["truncated"] and out["text"]==buf.value[:2048]
                    r.update(units=len(out["text"]),reported_length=out["reported_length"],observation_us=out["observation_us"])
                else:
                    assert len(controls)==96 and all(n["control_id"]!=3000 for n in controls)
                    t=dict(controls[0])
                    if case in ("replace","replace_stale_value"):
                        value="Native document replacement"
                        before=state(root)
                        action={"type":"desktop_native_document_replace","target":t,"expected":"" if case=="replace" else "stale text","value":value,"allow_format_loss":False}
                        if case=="replace":
                            v=s.act(action);before[t["control_id"]]=value;assert state(root)==before and not v["save_dispatched"]
                            r["dispatch_us"]=v["dispatch_us"]
                        else:
                            err=s.act(action,deny=True);assert "precondition mismatch" in err and state(root)==before
                            r["denial"]=err
                    elif case=="password_denial":
                        u.GetDlgItem.argtypes=[W.HWND,C.c_int];u.GetDlgItem.restype=W.HWND
                        t["handle"]=u.GetDlgItem(root["handle"],3000);t["control_id"]=3000
                    else:t["process_created"]+=1
                    if case in ("password_denial","stale_process"):
                        err=s.act({"type":"desktop_native_document_read","target":t},deny=True)
                        assert ("password document denied" in err if case=="password_denial" else "stale native document process" in err),err
                        assert set(state(root).values())=={""}
                        r["denial"]=err
                r["verified"]=True
        except Exception as exc:r["error"]=repr(exc)[:2000]
        finally:
            if child.poll() is None:child.terminate();child.wait(timeout=5)
        rows.append(r);print("UEP_NATIVE_DOCUMENT_TRIAL",json.dumps(r),flush=True)
    print("UEP_NATIVE_DOCUMENT_RESULT",json.dumps({"planned":len(rows),"verified":sum(r["verified"] for r in rows)}),flush=True)
    assert all(r["verified"] for r in rows)
def search_ab():
    rows=[]
    for seed in range(701,701+a.seeds):
        child=subprocess.Popen([fixture,str(seed)],stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
        r={"seed":seed,"verified":False}
        try:
            time.sleep(.3)
            with Session() as s:
                roots=[w for w in s.act({"type":"desktop_inspect"})["windows"] if w["pid"]==child.pid];assert len(roots)==1
                root=roots[0];before=state(root)
                q={"window":root,"process_created":created(child.pid),"path":[],"parent_runtime":[],"offset":0,"limit":16}
                live=[];fast=[];omitted=[]
                for j,expected in enumerate(random.Random(seed).sample(sorted(before),2)):
                    req={"root":q,"query":{"capability":"set_value","automation_id":str(expected)},"max_pages":24,"max_depth":8,"cached":False}
                    order=[False,True] if (seed+j)%2 else [True,False];pair={}
                    for mode in order:
                        req["exact_prefilter"]=mode;pair[mode]=s.act({"type":"desktop_uia_search","request":req})
                    a0,a1=pair[False],pair[True]
                    for key in ("candidates","candidate_count","top_tie_count","visible_traversal_exhausted","pages","visited_nodes","skipped","identity_skipped","pending_pages","status"):
                        assert a0[key]==a1[key],("prefilter divergence",key)
                    assert a1["visible_traversal_exhausted"] and a1["candidate_count"]==1 and a1["metadata_only_nodes"]>=95
                    assert u.GetDlgCtrlID(a1["candidates"][0]["target"]["native_handle"])==expected
                    live.append(a0["observation_us"]);fast.append(a1["observation_us"]);omitted.append(a1["metadata_only_nodes"])
                assert state(root)==before,"search changed native state"
                r.update(verified=True,live_us=live,prefilter_us=fast,metadata_only=omitted)
        except Exception as exc:r["error"]=repr(exc)[:2000]
        finally:
            if child.poll() is None:child.terminate();child.wait(timeout=5)
        rows.append(r);print("UEP_SEARCH_AB_TRIAL",json.dumps(r),flush=True)
    import statistics
    x=[t for r in rows if r["verified"] for t in r["live_us"]];y=[t for r in rows if r["verified"] for t in r["prefilter_us"]]
    def p95(v):return sorted(v)[math.ceil(.95*len(v))-1] if v else None
    print("UEP_SEARCH_AB_RESULT",json.dumps({"planned":len(rows),"verified":sum(r["verified"] for r in rows),"matched_pairs":len(x),"live_median_us":statistics.median(x) if x else None,"prefilter_median_us":statistics.median(y) if y else None,"live_p95_us":p95(x),"prefilter_p95_us":p95(y),"default_changed":False}),flush=True)
    assert all(r["verified"] for r in rows)
def goal_test():
    rows=[]
    for seed in range(801,807):
        child=subprocess.Popen([fixture,str(seed)],stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
        r={"seed":seed,"verified":False}
        try:
            time.sleep(.3)
            with Session(goals=True) as s:
                roots=[w for w in s.act({"type":"desktop_inspect"})["windows"] if w["pid"]==child.pid];assert len(roots)==1
                root=roots[0];before=state(root);rng=random.Random(seed);ids=rng.sample(sorted(before),2)
                q={"window":root,"process_created":created(child.pid),"path":[],"parent_runtime":[],"offset":0,"limit":16}
                timings=[]
                for j,id in enumerate([ids[0],ids[1],ids[0]]):
                    value=f"Updated {seed}/{j}"
                    goal={"scope":q,"query":{"capability":"set_value","automation_id":str(id)},"desired":{"kind":"text","value":value}}
                    def discover(a):
                        assert a["type"]=="desktop_uia_search" and a["request"]["root"]==q and a["request"]["query"]==goal["query"]
                    def mutate(a):
                        assert a["type"]=="desktop_uia_set_value" and a["target"]["root"]==root
                        assert u.GetDlgCtrlID(a["target"]["native_handle"])==id and a["expected"]==before[id] and a["value"]==value
                    start=time.perf_counter_ns()
                    v,tr=s.goal({"request":"goal","goal":goal},[discover,mutate])
                    assert len(tr)==2 and not v["observation"]["automatic_approval"] and v["observation"]["model_calls"]==0
                    before[id]=value;assert state(root)==before
                    timings.append({"total_us":(time.perf_counter_ns()-start)//1000,"discovery_us":v["observation"]["discovery_us"],"dispatch_us":tr[1]["dispatch_us"]})
                # Invalid automation ID must never cause mutation or substitution.
                goal={"scope":q,"query":{"capability":"set_value","automation_id":"99999"},"desired":{"kind":"text","value":"unsafe"}}
                v,tr=s.goal({"request":"goal","goal":goal},[discover],deny=True)
                assert len(tr)==1 and state(root)==before
                r.update(verified=True,goals=3,missing_target_denied=True,timings=timings)
        except Exception as e:r["error"]=repr(e)[:2000]
        finally:
            if child.poll() is None:child.terminate();child.wait(timeout=5)
        rows.append(r);print("UEP_GOAL_TRIAL",json.dumps(r),flush=True)
    print("UEP_GOAL_RESULT",json.dumps({"planned":len(rows),"verified":sum(r["verified"] for r in rows),"verified_goals":sum(r.get("goals",0) for r in rows),"missing_target_denials":sum(r.get("missing_target_denied",False) for r in rows),"qualification":False}),flush=True)
    assert all(r["verified"] for r in rows)
def label_goal_test():
    rows=[]
    u.GetDlgItem.argtypes=[W.HWND,C.c_int];u.GetDlgItem.restype=W.HWND
    for case in ("toggle_label","range_id","grid_read","duplicate_label"):
        child=subprocess.Popen([fixture,"901 patterns"],stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
        r={"case":case,"verified":False}
        try:
            await_fixture_ready(child)
            with Session(goals=True) as s:
                root=next(w for w in s.act({"type":"desktop_inspect"})["windows"] if w["pid"]==child.pid)
                q={"window":root,"process_created":created(child.pid),"path":[],"parent_runtime":[],"offset":0,"limit":16}
                def scalar(id,msg):
                    out=C.c_size_t();h=u.GetDlgItem(root["handle"],id)
                    assert h and u.SendMessageTimeoutW(h,msg,0,0,3,1000,C.byref(out));return out.value
                if case=="toggle_label":query={"capability":"toggle","name":"Enable option"};desired={"kind":"toggle","value":True};expected_id=4004
                elif case=="range_id":query={"capability":"range_value","automation_id":"4001"};desired={"kind":"range","value":70};expected_id=4001
                elif case=="grid_read":query={"capability":"read_grid","automation_id":"4008"};desired={"kind":"read_grid"};expected_id=4008
                else:query={"capability":"toggle","name":"Duplicate option"};desired={"kind":"toggle","value":True};expected_id=None
                def discover(a):
                    assert a["type"]=="desktop_uia_search" and a["request"]["query"]==query and a["request"]["root"]==q
                    if "name" in query:assert a["request"]["exact_name"]
                def dispatch(a):
                    assert a["type"]==("desktop_uia_read_pattern" if case=="grid_read" else "desktop_uia_transition")
                    assert a["target"]["root"]==root and u.GetDlgCtrlID(a["target"]["native_handle"])==expected_id
                before=[scalar(i,0xf0) for i in (4004,4009,4010)]
                v,tr=s.goal({"request":"goal","goal":{"scope":q,"query":query,"desired":desired}},[discover] if expected_id is None else [discover,dispatch],deny=expected_id is None)
                after=[scalar(i,0xf0) for i in (4004,4009,4010)]
                if case=="duplicate_label":assert len(tr)==1 and before==after and "unique exact candidate" in v["error"]
                elif case=="toggle_label":assert after==[1,0,0] and len(tr)==2
                elif case=="range_id":assert scalar(4001,0x400)==70 and before==after
                else:assert tr[1]["state"]["rows"]==scalar(4008,0x1004)==3 and tr[1]["state"]["columns"]==2 and before==after
                r.update(verified=True,discovery_us=tr[0]["observation_us"],dispatch_us=tr[-1].get("dispatch_us"),actions=len(tr))
        except Exception as e:r["error"]=repr(e)[:2000]
        finally:
            if child.poll() is None:child.terminate();child.wait(timeout=5)
        rows.append(r);print("UEP_LABEL_GOAL_TRIAL",json.dumps(r),flush=True)
    print("UEP_LABEL_GOAL_RESULT",json.dumps({"planned":len(rows),"verified":sum(r["verified"] for r in rows)}),flush=True)
    assert all(r["verified"] for r in rows)

def workflow_test():
    # Development only: fixture layouts are known and expected results
    # come from the independent native whole-window state oracle.
    rows=[]
    for seed in range(1001,1007):
        for negative in (False,True):
            child=subprocess.Popen([fixture,str(seed)],stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
            row={"seed":seed,"negative":negative,"verified":False}
            try:
                time.sleep(.35)
                with Session(goals=True) as s:
                    roots=[w for w in s.act({"type":"desktop_inspect"})["windows"] if w["pid"]==child.pid]
                    assert len(roots)==1
                    root=roots[0];expected=state(root)
                    first,second=random.Random(seed).sample(sorted(expected),2)
                    q={"window":root,"process_created":created(child.pid),"path":[],"parent_runtime":[],"offset":0,"limit":16}
                    ids=[first,99999 if negative else second,first]
                    goals=[];checks=[]
                    def discovery_check(action,query):
                        assert action["type"]=="desktop_uia_search"
                        assert action["request"]["root"]==q and action["request"]["query"]==query
                        assert state(root)==expected,"previous goal not independently verified"
                    def mutation_check(action,id,value):
                        assert action["type"]=="desktop_uia_set_value" and action["target"]["root"]==root
                        assert u.GetDlgCtrlID(action["target"]["native_handle"])==id
                        assert action["expected"]==expected[id] and action["value"]==value
                        expected[id]=value
                    for j,id in enumerate(ids):
                        query={"capability":"set_value","automation_id":str(id)}
                        value=f"Workflow {seed}/{j}"
                        goals.append({"scope":q,"query":query,"desired":{"kind":"text","value":value}})
                        if negative and j==2:continue
                        checks.append(lambda action,query=query:discovery_check(action,query))
                        if not (negative and j==1):
                            checks.append(lambda action,id=id,value=value:mutation_check(action,id,value))
                    start=time.perf_counter_ns()
                    result,trace=s.goal({"request":"workflow","workflow":{"goals":goals}},checks,deny=negative)
                    assert len(trace)==(3 if negative else 6)
                    assert state(root)==expected,"final native state mismatch"
                    if negative:
                        assert "stopped at goal 2" in result["error"] and "1 earlier goals verified" in result["error"]
                    else:
                        out=result["observation"]
                        assert out["verified_goals"]==3 and not out["automatic_approval"] and not out["atomic"]
                        assert out["verification_scope"]=="each_goal_at_completion_not_simultaneous_final_state"
                    row.update(verified=True,actions=len(trace),elapsed_us=(time.perf_counter_ns()-start)//1000,
                               dispatch_us=[o["dispatch_us"] for o in trace if "dispatch_us" in o])
            except Exception as e:row["error"]=repr(e)[:2000]
            finally:
                if child.poll() is None:child.terminate();child.wait(timeout=5)
            rows.append(row);print("UEP_WORKFLOW_TRIAL",json.dumps(row),flush=True)
    print("UEP_WORKFLOW_RESULT",json.dumps({"planned":len(rows),"verified":sum(r["verified"] for r in rows),"qualification":False}),flush=True)
    assert all(r["verified"] for r in rows)

def scoped_goal_test():
    # New trials on the existing nested native fixture. Independent HWND
    # ancestry and all 96 field values are checked; not a blind holdout.
    rows=[]
    u.GetParent.argtypes=[W.HWND];u.GetParent.restype=W.HWND
    for seed in (1402,1404,1406):
        child=subprocess.Popen([fixture,str(seed)],stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
        row={"seed":seed,"verified":False,"qualification":False}
        try:
            time.sleep(.35)
            with Session(goals=True) as s:
                root=next(w for w in s.act({"type":"desktop_inspect"})["windows"] if w["pid"]==child.pid)
                before=state(root);parents={}
                @CB
                def visit(h,_):
                    id=u.GetDlgCtrlID(h)
                    if 1000<=id<1096:parents[id]=u.GetParent(h)
                    return True
                u.EnumChildWindows(root["handle"],visit,0)
                assert len(parents)==96 and len(set(parents.values()))==4
                id=random.Random(seed).choice(sorted(parents))
                outside=next(i for i in sorted(parents) if parents[i]!=parents[id])
                q={"window":root,"process_created":created(child.pid),"path":[],"parent_runtime":[],"offset":0,"limit":16}
                query={"capability":"set_value","automation_id":str(id)}
                search={"type":"desktop_uia_search","request":{"root":q,"query":query,"max_pages":24,"max_depth":12,"cached":False,"exact_prefilter":True}}
                full=s.act(search)
                assert full["visible_traversal_exhausted"] and full["candidate_count"]==1
                candidate=full["candidates"][0];target=candidate["target"]
                assert len(target["tree_path"])>=2 and candidate["observed_parent_runtime"]
                assert u.GetParent(target["native_handle"])==parents[id]
                scope=dict(q,path=target["tree_path"][:-1],parent_runtime=candidate["observed_parent_runtime"])
                value=f"Scoped {seed}"
                def discover(action):
                    assert action["type"]=="desktop_uia_search" and action["request"]["root"]==scope
                def mutate(action):
                    assert action["type"]=="desktop_uia_set_value"
                    t=action["target"]
                    assert t["tree_path"][:-1]==scope["path"] and u.GetParent(t["native_handle"])==parents[id]
                    assert u.GetDlgCtrlID(t["native_handle"])==id and action["value"]==value
                goal={"scope":scope,"query":query,"desired":{"kind":"text","value":value}}
                result,trace=s.goal({"request":"goal","goal":goal},[discover,mutate])
                before[id]=value
                assert state(root)==before and len(trace)==2
                assert result["observation"]["discovery_scope"]=="pinned_container_descendants"
                scoped=trace[0]
                assert scoped["visible_traversal_exhausted"] and scoped["candidate_count"]==1
                assert scoped["pages"]<full["pages"]
                # A real field in another group must not resolve in this scope.
                goal["query"]={"capability":"set_value","automation_id":str(outside)}
                result,trace=s.goal({"request":"goal","goal":goal},[discover],deny=True)
                assert len(trace)==1 and trace[0]["candidate_count"]==0 and state(root)==before
                row.update(verified=True,full_pages=full["pages"],scoped_pages=scoped["pages"],
                           full_us=full["observation_us"],scoped_us=scoped["observation_us"],outside_scope_denied=True)
        except Exception as e:row["error"]=repr(e)[:2000]
        finally:
            if child.poll() is None:child.terminate();child.wait(timeout=5)
        rows.append(row);print("UEP_SCOPED_GOAL_TRIAL",json.dumps(row),flush=True)
    print("UEP_SCOPED_GOAL_RESULT",json.dumps({"planned":len(rows),"verified":sum(r["verified"] for r in rows),"qualification":False}),flush=True)
    assert all(r["verified"] for r in rows)

def appearance_goal_test():
    # A real Win32 control is created by the application on invocation.
    # Independent HWND oracle counts clicks and reads the witness label.
    u.GetDlgItem.argtypes=[W.HWND,C.c_int];u.GetDlgItem.restype=W.HWND
    u.IsWindowVisible.argtypes=[W.HWND];u.IsWindowVisible.restype=W.BOOL
    rows=[]
    for seed in (1501,1502,1503):
        child=subprocess.Popen([fixture,f"{seed} appearance"],stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
        row={"seed":seed,"verified":False,"qualification":False}
        try:
            await_fixture_ready(child)
            with Session(goals=True) as s:
                root=next(w for w in s.act({"type":"desktop_inspect"})["windows"] if w["pid"]==child.pid)
                def text(id):
                    h=u.GetDlgItem(root["handle"],id)
                    assert h and u.IsWindowVisible(h)
                    buf=C.create_unicode_buffer(128)
                    n=C.c_size_t()
                    assert u.SendMessageTimeoutW(h,13,len(buf),C.addressof(buf),3,1000,C.byref(n)) and n.value>0
                    return buf.value
                assert not u.GetDlgItem(root["handle"],4101) and text(4102)=="0"
                q={"window":root,"process_created":created(child.pid),"path":[],"parent_runtime":[],"offset":0,"limit":16}
                query={"capability":"invoke","automation_id":"4100"}
                actions=[]
                def discover(a):
                    assert a["type"]=="desktop_uia_search" and a["request"]["root"]==q and a["request"]["query"]==query
                def invoke(a):
                    assert a["type"]=="desktop_uia_invoke_appear" and a["witness_id"]=="4101" and a["expected_name"]=="Ready"
                    assert u.GetDlgCtrlID(a["target"]["native_handle"])==4100 and a["target"]["tree_path"]
                    assert not a["target"].get("hosted") and not u.GetDlgItem(root["handle"],4101)
                    actions.append(a)
                goal={"scope":q,"query":query,"desired":{"kind":"invoke_appear","witness_id":"4101","expected_name":"Ready"}}
                result,trace=s.goal({"request":"goal","goal":goal},[discover,invoke])
                assert result["observation"]["verified"] and len(trace)==2
                assert text(4101)=="Ready" and text(4102)=="1"
                err=s.act(actions[0],deny=True)
                assert "appearance witness already visible" in err and text(4102)=="1"
                row.update(verified=True,dispatch_us=trace[1]["dispatch_us"],preexisting_witness_denied=True,click_count=1)
        except Exception as e:row["error"]=repr(e)[:2000]
        finally:
            if child.poll() is None:child.terminate();child.wait(timeout=5)
        rows.append(row);print("UEP_APPEARANCE_TRIAL",json.dumps(row),flush=True)
    print("UEP_APPEARANCE_RESULT",json.dumps({"planned":len(rows),"verified":sum(r["verified"] for r in rows),"qualification":False}),flush=True)
    assert all(r["verified"] for r in rows)

def disappearance_goal_test():
    import os
    assert os.environ.get("GITHUB_ACTIONS")=="true"
    u.GetDlgItem.argtypes=[W.HWND,C.c_int];u.GetDlgItem.restype=W.HWND
    u.IsWindow.argtypes=[W.HWND];u.IsWindow.restype=W.BOOL
    rows=[]
    for seed,case in [(1520,"disappear"),(1521,"disappear"),(1522,"retain"),(1523,"wrong_witness"),(1524,"disappear"),(1525,"wrong_witness")]:
        child=subprocess.Popen([fixture,f"{seed} appearance"+(" disappear" if case!="retain" else "")+(" slowtransition" if seed>=1524 else "")],stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
        row={"seed":seed,"case":case,"verified":False}
        try:
            await_fixture_ready(child)
            with Session() as session:
                root=next(w for w in session.act({"type":"desktop_inspect"})["windows"] if w["pid"]==child.pid)
                scope=dict(window=root,process_created=created(child.pid),path=[],parent_runtime=[],offset=0,limit=16)
                trigger=u.GetDlgItem(root["handle"],4100)
                assert trigger and not u.GetDlgItem(root["handle"],4101)
                def text(id):
                    h=u.GetDlgItem(root["handle"],id);assert h
                    buf=C.create_unicode_buffer(128);n=C.c_size_t()
                    assert u.SendMessageTimeoutW(h,13,len(buf),C.addressof(buf),3,1000,C.byref(n))
                    return buf.value
                assert text(4102)=="0"
                page=session.act({"type":"desktop_uia_page","request":scope})
                target,=[n["target"] for n in page["nodes"] if n.get("target") and n["target"].get("native_handle")==trigger]
                action=dict(type="desktop_uia_invoke_disappear",target=target,witness_id="4101",expected_name="Wrong" if case=="wrong_witness" else "Ready")
                if case in ("retain","wrong_witness"):
                    err=session.act(action,deny=True)
                    assert ("trigger disappearance and witness not jointly verified" if case=="retain" else "appearance label mismatch") in err,err
                    # Failed postcondition is NOT a second write or a
                    # claim that nothing happened. Count the one action.
                    assert text(4102)=="1" and text(4101)=="Ready"
                    if case=="retain":assert u.IsWindow(trigger)
                    row.update(verified=True,refused=True,clicks=1)
                else:
                    obs=session.act(action)
                    assert obs["verified"] and obs["target_disappearance_verified"]
                    assert not u.IsWindow(trigger) and not u.GetDlgItem(root["handle"],4100)
                    assert text(4102)=="1" and text(4101)=="Ready"
                    row.update(verified=True,mutation=True,clicks=1,dispatch_us=obs["dispatch_us"])
        except Exception as err:row["error"]=repr(err)[:700]
        finally:
            if child.poll() is None:child.terminate();child.wait(timeout=5)
        rows.append(row);print("UEP_DISAPPEARANCE_TRIAL",json.dumps(row),flush=True)
    mutations=sum(r["verified"] and r.get("mutation",False) for r in rows)
    refusals=sum(r["verified"] and r.get("refused",False) for r in rows)
    print("UEP_DISAPPEARANCE_RESULT",json.dumps(dict(planned=6,verified_mutations=mutations,verified_refusals=refusals,qualification=False)),flush=True)
    assert mutations==3 and refusals==3

def observed_transition_test():
    # Real UIA TogglePattern and HWND oracle, with deliberate control replacement
    # and no access to product logic from the fixture.
    import os
    assert os.environ.get("GITHUB_ACTIONS")=="true"
    u.GetDlgItem.argtypes=[W.HWND,C.c_int];u.GetDlgItem.restype=W.HWND
    u.IsWindow.argtypes=[W.HWND];u.IsWindow.restype=W.BOOL
    u.GetWindow.argtypes=[W.HWND,W.UINT];u.GetWindow.restype=W.HWND
    cases=["retain","replace","replace","wrongstate","preduplicate","postduplicate","stale","strict_replace"]
    rows=[]
    for seed,case in enumerate(cases,49200):
        child=subprocess.Popen([fixture,f"{seed} statecontract {case}"],stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
        row=dict(seed=seed,case=case,verified=False)
        try:
            await_fixture_ready(child)
            with Session() as s:
                root=next(w for w in s.act({"type":"desktop_inspect"})["windows"] if w["pid"]==child.pid)
                h=root["handle"];old=u.GetDlgItem(h,4301);assert old
                def msg(hwnd,m):
                    n=C.c_size_t();assert u.SendMessageTimeoutW(hwnd,m,0,0,3,1000,C.byref(n))
                    return n.value
                def inventory():
                    items=[];item=u.GetWindow(h,5)
                    while item:
                        if u.GetDlgCtrlID(item)==4301:items.append((item,msg(item,0xF0)))
                        item=u.GetWindow(item,2)
                    return items
                assert msg(h,0x8000+90)==1
                before=inventory()
                assert len(before)==(2 if case=="preduplicate" else 1) and all(v==0 for _,v in before)
                scope=dict(window=root,process_created=created(child.pid),path=[],parent_runtime=[],offset=0,limit=16)
                page=s.act({"type":"desktop_uia_page","request":scope})
                target,=[n["target"] for n in page["nodes"] if n.get("target") and n["target"].get("native_handle")==old]
                action=dict(type="desktop_uia_transition" if case=="strict_replace" else "desktop_uia_observed_transition",
                            target=target,change=dict(pattern="toggle",expected=False,value=True))
                if case=="stale":
                    assert msg(h,0x8000+91)==1 and not u.IsWindow(old)
                if case in ("retain","replace"):
                    v=s.act(action)
                    assert v["verified"] and v["scope_state_verified"] and v["same_element_after_dispatch_proven"] is False and v["additional_action_authorized"] is False and "post_target" not in v
                    after=inventory()
                    assert len(after)==1 and after[0][1]==1 and msg(h,0x8000+90)==2
                    assert (after[0][0]==old)==(case=="retain")
                    if case=="replace":assert not u.IsWindow(old)
                    row.update(verified=True,mutation=True,dispatch_us=v["dispatch_us"],replaced=case=="replace")
                else:
                    err=s.act(action,deny=True)
                    if case in ("preduplicate","stale"):
                        assert msg(h,0x8000+90)==1 and all(v==0 for _,v in inventory()),err
                        if case=="preduplicate":assert "predicate target ambiguous" in err,err
                        else:assert "stale" in err or "identity" in err,err
                    else:
                        assert msg(h,0x8000+90)==2,err
                        after=inventory()
                        assert not u.IsWindow(old)
                        if case=="wrongstate":assert len(after)==1 and after[0][1]==0 and "outcome uncertain" in err,err
                        elif case=="postduplicate":assert len(after)==2 and "predicate target ambiguous" in err,err
                        else:assert len(after)==1 and after[0][1]==1,err
                    row.update(verified=True,refused=True,error_phase=err[:220])
        except Exception as err:row["error"]=repr(err)[:700]
        finally:
            if child.poll() is None:child.terminate();child.wait(timeout=5)
        rows.append(row);print("UEP_OBSERVED_TRANSITION_TRIAL",json.dumps(row),flush=True)
    mutations=sum(r["verified"] and r.get("mutation",False) for r in rows)
    refusals=sum(r["verified"] and r.get("refused",False) for r in rows)
    print("UEP_OBSERVED_TRANSITION_RESULT",json.dumps(dict(planned=len(cases),verified_mutations=mutations,verified_refusals=refusals,qualification=False)),flush=True)
    assert mutations==3 and refusals==5

def observed_expand_test():
    import os
    assert os.environ.get("GITHUB_ACTIONS")=="true"
    u.GetDlgItem.argtypes=[W.HWND,C.c_int];u.GetDlgItem.restype=W.HWND
    rows=[]
    for seed in (49300,49301):
        child=subprocess.Popen([fixture,f"{seed} expandcontract"],stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
        row=dict(seed=seed,verified=False)
        try:
            await_fixture_ready(child)
            with Session() as s:
                root=next(w for w in s.act({"type":"desktop_inspect"})["windows"] if w["pid"]==child.pid)
                h=u.GetDlgItem(root["handle"],4302);assert h,("missing fixture combo",root)
                def get(m):
                    n=C.c_size_t();assert u.SendMessageTimeoutW(h,m,0,0,3,1000,C.byref(n))
                    return n.value
                scope=dict(window=root,process_created=created(child.pid),path=[],parent_runtime=[],offset=0,limit=16)
                initial=(get(0x157),get(0x147))
                assert initial==(0,0),("native initial state",initial)
                for expected,value in ((False,True),(True,False)):
                    page=s.act({"type":"desktop_uia_page","request":scope})
                    matches=[n["target"] for n in page["nodes"] if n.get("target") and n["target"].get("native_handle")==h]
                    assert len(matches)==1,("combo native mapping",len(matches))
                    target=matches[0]
                    row.setdefault("selectors",[]).append({k:target[k] for k in ("name","automation_id","role")})
                    assert target["name"] and target["automation_id"] and target["role"]==50003,("observed-state metadata prerequisite",row["selectors"][-1])
                    v=s.act(dict(type="desktop_uia_observed_transition",target=target,change=dict(pattern="expand_collapse",expected=expected,value=value)))
                    assert v["scope_state_verified"] and v["predicate_policy"]=="unique_fresh_or_native_equivalent_retained_identity" and v["same_element_after_dispatch_proven"] is False and "post_target" not in v,("invalid outcome contract",v)
                    actual=(bool(get(0x157)),get(0x147))
                    assert actual==(value,0),("independent native postcondition",actual,value)
                row.update(verified=True,transitions=2)
        except Exception as err:row["error"]=repr(err)[:700]
        finally:
            if child.poll() is None:child.terminate();child.wait(timeout=5)
        rows.append(row);print("UEP_OBSERVED_EXPAND_TRIAL",json.dumps(row),flush=True)
    print("UEP_OBSERVED_EXPAND_RESULT",json.dumps(dict(planned=4,verified=sum(r.get("transitions",0) for r in rows if r["verified"]),qualification=False)),flush=True)
    assert all(r["verified"] for r in rows)

if a.goal_test:
    goal_test();label_goal_test();workflow_test();scoped_goal_test();appearance_goal_test();disappearance_goal_test();observed_transition_test();observed_expand_test();raise SystemExit(0)

def batch_search_ab():
    # Paired cloud benchmark, including cold first access, no warm-up
    # exclusions. It measures discovery, not native mutation dispatch.
    import statistics
    rows=[]
    keys=("candidates","candidate_count","top_tie_count","visible_traversal_exhausted",
          "pages","visited_nodes","skipped","identity_skipped","pending_pages","status")
    for seed in range(1101,1107):
        child=subprocess.Popen([fixture,str(seed)],stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
        row={"seed":seed,"verified":False,"pairs":[]}
        try:
            time.sleep(.35)
            with Session() as s:
                roots=[w for w in s.act({"type":"desktop_inspect"})["windows"] if w["pid"]==child.pid]
                assert len(roots)==1
                root=roots[0];before=state(root)
                q={"window":root,"process_created":created(child.pid),"path":[],"parent_runtime":[],"offset":0,"limit":16}
                ids=random.Random(seed).sample(sorted(before),3)
                for n in (2,4):
                    # The four-query workload includes an absent selector.
                    # Its absence must agree across both routes.
                    wanted=ids[:2] if n==2 else ids+[99999]
                    queries=[{"capability":"set_value","automation_id":str(i)} for i in wanted]
                    budget={"root":q,"max_pages":24,"max_depth":8}
                    order=["separate","batch"] if (seed+n//2)%2 else ["batch","separate"]
                    observations={};wall={}
                    for mode in order:
                        start=time.perf_counter_ns()
                        if mode=="separate":
                            out=[s.act({"type":"desktop_uia_search","request":dict(budget,query=x,cached=False,exact_prefilter=True)}) for x in queries]
                        else:
                            result=s.act({"type":"desktop_uia_search_batch","request":dict(budget,queries=queries)})
                            assert result["authorization"]=="proposal_only" and result["shared_traversal"]
                            out=result["results"];assert len(out)==n
                        wall[mode]=(time.perf_counter_ns()-start)//1000
                        observations[mode]=out
                    for id,left,right in zip(wanted,observations["separate"],observations["batch"]):
                        for key in keys:assert left[key]==right[key],("batch divergence",id,key)
                        assert right["authorization"]=="proposal_only" and right["visible_traversal_exhausted"]
                        if id in before:
                            assert right["candidate_count"]==1
                            candidate=right["candidates"][0]
                            assert u.GetDlgCtrlID(candidate["target"]["native_handle"])==id
                            assert candidate["observed_value"]==before[id] and not candidate["value_omitted"]
                        else:assert right["candidate_count"]==0
                    assert state(root)==before,"discovery changed native state"
                    row["pairs"].append({"queries":n,"order":order,"separate_wall_us":wall["separate"],
                        "batch_wall_us":wall["batch"],"separate_observation_us":sum(x["observation_us"] for x in observations["separate"]),
                        "batch_observation_us":observations["batch"][0]["observation_us"]})
                row["verified"]=True
        except Exception as e:row["error"]=repr(e)[:2000]
        finally:
            if child.poll() is None:child.terminate();child.wait(timeout=5)
        rows.append(row);print("UEP_BATCH_AB_TRIAL",json.dumps(row),flush=True)
    for n in (2,4):
        matched=[p for r in rows if r["verified"] for p in r["pairs"] if p["queries"]==n]
        summary={"queries":n,"planned":len(rows),"matched":len(matched),"qualification":False,"default_changed":False,
                 "scope":"read-only discovery; not native dispatch or end-to-end task speed"}
        for key in ("separate_wall_us","batch_wall_us","separate_observation_us","batch_observation_us"):
            vals=sorted(p[key] for p in matched)
            summary[key+"_median"]=statistics.median(vals) if vals else None
            summary[key+"_p95"]=vals[math.ceil(.95*len(vals))-1] if vals else None
        print("UEP_BATCH_AB_RESULT",json.dumps(summary),flush=True)
    assert all(r["verified"] for r in rows)


def indexed_search_test():
    # Process-scoped subscription plus live native page revalidation.
    # Only test-owned fixture, no user desktop or personal data.
    rows=[]
    for seed in (1201,1202,1203):
        child=subprocess.Popen([fixture,str(seed)],stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
        row={"seed":seed,"verified":False,"qualification":False}
        try:
            time.sleep(.5)
            with Session() as s:
                roots=[w for w in s.act({"type":"desktop_inspect"})["windows"] if w["pid"]==child.pid]
                assert len(roots)==1
                root=roots[0];before=state(root)
                id=random.Random(seed).choice(sorted(before))
                q={"window":root,"process_created":created(child.pid),"path":[],"parent_runtime":[],"offset":0,"limit":16}
                req={"root":q,"query":{"capability":"set_value","automation_id":str(id)},"max_pages":24,"max_depth":12,"cached":False,"exact_prefilter":True}
                action={"type":"desktop_uia_indexed_search","request":req}
                full=s.act(action)
                assert not full["index_hit"] and full["index_stored"] and full["visible_traversal_exhausted"]
                hit=s.act(action)
                assert hit["index_hit"] and not hit["visible_traversal_exhausted"] and not hit["whole_tree_complete"]
                assert not hit["global_uniqueness_verified"] and not hit["absence_of_events_proves_unchanged"]
                assert hit["authorization"]=="proposal_only"
                assert hit["candidates"]==full["candidates"]
                assert state(root)==before
                # Test fixture emits a native process event; no OpenDive
                # action is involved, so invalidation cannot be attributed
                # to the broker's ordinary action-boundary invalidation.
                out=C.c_size_t()
                assert u.SendMessageTimeoutW(root["handle"],0x8000+81,0,0,3,1000,C.byref(out)) and out.value==1
                time.sleep(.1)
                after_event=s.act(action)
                assert not after_event["index_hit"],"external WinEvent did not invalidate"
                assert after_event["candidates"]==full["candidates"]
                # An unrelated approved desktop observation invalidates.
                s.act({"type":"desktop_inspect"})
                after_action=s.act(action)
                assert not after_action["index_hit"]
                assert after_action["candidates"]==full["candidates"] and state(root)==before
                # Changing the query cannot reuse the previous proposal.
                other=next(i for i in sorted(before) if i!=id)
                other_req=dict(req,query=dict(req["query"],automation_id=str(other)))
                other_result=s.act({"type":"desktop_uia_indexed_search","request":other_req})
                assert not other_result["index_hit"] and other_result["candidate_count"]==1
                assert u.GetDlgCtrlID(other_result["candidates"][0]["target"]["native_handle"])==other
                again=s.act(action)
                assert not again["index_hit"] and again["candidates"]==full["candidates"]
                # External mutation of the test-owned HWND. A live hint or
                # fallback must return the new value, never old cached text.
                h=again["candidates"][0]["target"]["native_handle"]
                value=f"External change {seed}";buf=C.create_unicode_buffer(value);result=C.c_size_t()
                assert u.SendMessageTimeoutW(h,0x000C,0,C.addressof(buf),3,1000,C.byref(result)) and result.value
                expected=dict(before);expected[id]=value
                assert state(root)==expected
                updated=s.act(action)
                assert updated["candidate_count"]==1 and updated["candidates"][0]["observed_value"]==value
                assert updated["candidates"][0]["target"]==again["candidates"][0]["target"]
                assert updated["authorization"]=="proposal_only" and state(root)==expected
                # Same HWND/PID with a forged process-creation identity
                # must fail closed, not fall back to another live process.
                stale=dict(req,root=dict(q,process_created=q["process_created"]+1))
                s.act({"type":"desktop_uia_indexed_search","request":stale},deny=True)
                assert state(root)==expected
                row.update(verified=True,full_us=full["observation_us"],hint_us=hit["observation_us"],
                           event_invalidated=True,action_invalidated=True,query_invalidated=True,
                           live_value_verified=True,stale_creation_denied=True,unchanged_state=True)
        except Exception as e:row["error"]=repr(e)[:2000]
        finally:
            if child.poll() is None:child.terminate();child.wait(timeout=5)
        rows.append(row);print("UEP_INDEXED_TRIAL",json.dumps(row),flush=True)
    print("UEP_INDEXED_RESULT",json.dumps({"planned":len(rows),"verified":sum(r["verified"] for r in rows),"qualification":False}),flush=True)
    assert all(r["verified"] for r in rows)

if a.search_ab:
    search_ab();batch_search_ab();indexed_search_test();raise SystemExit(0)
if a.document_test:
    document_test();raise SystemExit(0)
if a.search_test:
    search_test();raise SystemExit(0)
if a.visual_model_test or a.visual_model_live:
    visual_model_test(live=a.visual_model_live);raise SystemExit(0)
if a.visual_reference_test:
    visual_reference_test();raise SystemExit(0)
if a.visual_watch_test:
    visual_watch_test();raise SystemExit(0)
def visual_goal_test():
    import os
    assert os.environ.get("GITHUB_ACTIONS")=="true" and os.environ.get("OPENDIVE_HIT_TEST_DISPOSABLE")=="1"
    u.GetForegroundWindow.restype=W.HWND
    u.SetForegroundWindow.argtypes=[W.HWND];u.SetForegroundWindow.restype=W.BOOL
    u.GetDlgItem.argtypes=[W.HWND,C.c_int];u.GetDlgItem.restype=W.HWND
    rows=[]
    for seed,phrase in [(48100,"Enable"),(48101,"Enable"),(48102,"Enable"),(48103,"Absent"),(48104,"Apply"),(48105,"Enable"),(48106,"Disable"),(48107,"Absent"),(48108,"Absent"),(48109,"Disable"),(48110,"Enable")]:
        assisted=seed>=48108
        reorder=seed==48110
        ambiguous=48105<=seed<=48107 or seed==48109
        child=subprocess.Popen([fixture,str(seed),"grounding","visualgoal"]+(["ambiguity"] if ambiguous else [])+(["reorder"] if reorder else []),stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
        row={"seed":seed,"phrase":phrase,"verified":False}
        try:
            time.sleep(.5)
            with Session(goals=True) as s:
                roots=[w for w in s.act({"type":"desktop_inspect"})["windows"] if w["pid"]==child.pid]
                assert len(roots)==1
                root=roots[0];h=u.GetDlgItem(root["handle"],4203);assert h
                if u.GetForegroundWindow()!=root["handle"]:u.SetForegroundWindow(root["handle"]);time.sleep(.2)
                assert u.GetForegroundWindow()==root["handle"]
                def state():
                    n=C.c_size_t();assert u.SendMessageTimeoutW(h,0xF0,0,0,3,1000,C.byref(n))
                    return n.value
                assert state()==0
                scope=dict(window=root,process_created=created(child.pid),path=[],parent_runtime=[],offset=0,limit=16)
                query=dict(capability="toggle",role_hint=50002)
                if not ambiguous:query["name"]="Enable"
                other=u.GetDlgItem(root["handle"],4204) if ambiguous else None
                def other_state():
                    if not other:return 0
                    n=C.c_size_t();assert u.SendMessageTimeoutW(other,0xF0,0,0,3,1000,C.byref(n))
                    return n.value
                goal=dict(scope=scope,query=query,desired=dict(kind="toggle",value=True))
                frame=dict(request="assisted_goal" if assisted else "visual_goal",goal=goal,phrase=phrase)
                s.p.stdin.write(json.dumps(frame)+"\n");s.p.stdin.flush()
                first=s.read();assert first["approval_required"] and first["action"]["type"]=="desktop_uia_search"
                s.p.stdin.write("y\n");s.p.stdin.flush();event=s.read();assert event["ok"]
                second=s.read()
                if assisted and not ambiguous:
                    assert second["approval_required"] and second["action"]["type"]=="desktop_uia_transition"
                    target=second["action"]["target"];assert target["native_handle"]==h and state()==0
                    s.p.stdin.write("y\n");s.p.stdin.flush();event=s.read();assert event["ok"],event
                    done=s.read();assert done["goal_done"] and done["ok"] and not done["observation"]["visual_confirmed"] and state()==1
                    post=event["observation"]["post_target"]
                    if reorder:
                        assert post["tree_path"]!=target["tree_path"] and post["runtime"]==target["runtime"]
                        # The raw goal frames consumed two worker actions.
                        # Preserve the client's persistent-worker sequence check.
                        s.seq+=2
                        page=s.act({"type":"desktop_uia_page","request":scope})
                        live=next(n["target"] for n in page["nodes"] if n.get("target") and n["target"].get("native_handle")==h)
                        assert live["tree_path"]==post["tree_path"]
                    row.update(verified=True,mutation=True,selective_native=True,relocated=reorder,dispatch_us=event["observation"]["dispatch_us"])
                    rows.append(row);print("G2_G4_VISUAL_GOAL_TRIAL",json.dumps(row),flush=True)
                    continue
                assert second["approval_required"] and second["action"]["type"]==("desktop_visual_resolve" if ambiguous else "desktop_visual_ground")
                req=second["action"]["request"];assert req["query"]==phrase
                if ambiguous:assert {t["native_handle"] for t in req["targets"]}=={h,other}
                else:assert req["native_target"]["native_handle"]==h
                assert state()==other_state()==0
                s.p.stdin.write("y\n");s.p.stdin.flush();event=s.read()
                if phrase in ("Absent","Apply"):
                    if ambiguous:assert not event["ok"] and "visual disambiguation requires one whole-frame phrase" in event["error"]
                    elif phrase=="Apply":assert not event["ok"] and "UIA hit verification" in event["error"]
                    else:assert event["ok"] and not event["observation"]["native_hit_verified"]
                    done=s.read();assert done["goal_done"] and not done["ok"] and state()==other_state()==0
                    row.update(verified=True,refused=True)
                else:
                    assert event["ok"] and event["observation"]["native_hit_verified"]
                    third=s.read();assert third["approval_required"] and third["action"]["type"]=="desktop_uia_transition"
                    chosen=event["observation"]["target"] if ambiguous else req["native_target"]
                    assert chosen["native_handle"]==(other if phrase=="Disable" else h)
                    assert third["action"]["target"]==chosen and state()==other_state()==0
                    s.p.stdin.write("y\n");s.p.stdin.flush();event=s.read();assert event["ok"]
                    done=s.read();assert done["goal_done"] and done["ok"] and done["observation"]["visual_confirmed"]
                    assert done["observation"]["visually_disambiguated"]==ambiguous
                    assert state()==int(phrase=="Enable") and other_state()==int(phrase=="Disable")
                    row.update(verified=True,mutation=True,dispatch_us=event["observation"]["dispatch_us"])
        except Exception as err:row["error"]=repr(err)[:500]
        finally:
            if child.poll() is None:child.terminate();child.wait(timeout=5)
        rows.append(row);print("G2_G4_VISUAL_GOAL_TRIAL",json.dumps(row),flush=True)
    mutations=sum(r.get("mutation",False) and r["verified"] for r in rows)
    refusals=sum(r.get("refused",False) and r["verified"] for r in rows)
    print("G2_G4_VISUAL_GOAL_RESULT",json.dumps(dict(planned=11,verified_mutations=mutations,verified_refusals=refusals,qualification=False)),flush=True)
    assert len(rows)==11 and mutations==8 and refusals==3

def visual_client_test(scroll=False,drag=False,typing=False):
    import os
    assert os.environ.get("GITHUB_ACTIONS")=="true" and os.environ.get("OPENDIVE_HIT_TEST_DISPOSABLE")=="1"
    u.GetForegroundWindow.restype=W.HWND
    u.SetForegroundWindow.argtypes=[W.HWND];u.SetForegroundWindow.restype=W.BOOL
    rows=[]
    for seed,case in enumerate(("valid","valid","stale","wrongwitness","duplicatewitness","alreadydone"),49700 if typing else 49600 if drag else 49500 if scroll else 49400):
        detents=1 if seed%2==0 else -2
        mode="typemode" if typing else "dragmode" if drag else ("scrollup" if detents>0 else "scrolldown") if scroll else "click"
        child=subprocess.Popen([fixture,str(seed),"visualcanvas",case,mode],stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
        row=dict(seed=seed,case=case,verified=False)
        scope=None;msg=None;action=None
        try:
            await_fixture_ready(child)
            with Session(goals=True,visual_input=True) as s:
                root=next(w for w in s.act({"type":"desktop_inspect"})["windows"] if w["pid"]==child.pid)
                h=root["handle"]
                if u.GetForegroundWindow()!=h:u.SetForegroundWindow(h);time.sleep(.2)
                assert u.GetForegroundWindow()==h,"fixture not foreground"
                def msg(m):
                    n=C.c_size_t();assert u.SendMessageTimeoutW(h,m,0,0,3,1000,C.byref(n))
                    return n.value
                assert msg(0x8000+93)==1
                assert msg(0x8000+95)==(2 if case=="alreadydone" else 1)
                scope={"window":root,"process_created":created(child.pid)}
                page=s.act({"type":"desktop_uia_page","request":dict(scope,path=[],parent_runtime=[],offset=0,limit=16)})
                assert not any(n.get("target",{}).get("name")=="Apply" for n in page["nodes"] if n.get("target"))
                ground=s.act({"type":"desktop_visual_ground","request":dict(scope,query="Draft" if typing else "Move" if drag else "Browse" if scroll else "Apply")})
                assert len(ground["candidates"])==1 and not ground["native_hit_verified"],ground
                box=ground["candidates"][0]
                row["ocr_text_angle_deg"]=ground.get("ocr_text_angle_deg")
                # Bind the proposal to its own OCR capture, not a later image.
                assert isinstance(ground["frame_sha256_base64"],str) and len(ground["frame_sha256_base64"])==64
                surface=dict(scope,source=ground["source"],frame_sha256_base64=ground["frame_sha256_base64"],target=box,witness="Completed")
                action=dict(type="desktop_visual_scroll",request=dict(surface=surface,detents=detents)) if scroll else dict(type="desktop_visual_click",request=surface)
                if drag:
                    dest=s.act({"type":"desktop_visual_ground","request":dict(scope,query="Drop")})
                    assert len(dest["candidates"])==1 and dest["frame_sha256_base64"]==ground["frame_sha256_base64"],dest
                    action=dict(type="desktop_visual_drag",request=dict(surface=surface,destination=dest["candidates"][0]))
                if typing:action=dict(type="desktop_visual_type",request=dict(surface=surface,text="draft 42"))
                if case=="stale":
                    assert msg(0x8000+94)==1;time.sleep(.15)
                if case=="valid":
                    v=s.act(action)
                    assert v["visible_witness_verified"] and v["input_dispatched"] and not v["native_identity_required"] and not v["task_outcome_verified"]
                    assert msg(0x8000+93)==2 and msg(0x8000+95)==2
                    if scroll:assert msg(0x8000+100)-1000==detents*120
                    if drag:assert msg(0x8000+101)>1
                    if typing:assert msg(0x8000+102)==2 and msg(0x8000+103)==9
                    row.update(verified=True,mutation=True,dispatch_us=v["dispatch_us"])
                else:
                    err=s.act(action,deny=True)
                    want={"stale":"approved visual frame changed","wrongwitness":"outcome uncertain","duplicatewitness":"visual witness ambiguous","alreadydone":"witness already visible"}[case]
                    assert want in err,err
                    assert msg(0x8000+93)==(1 if case in ("stale","alreadydone") else 2),err
                    assert msg(0x8000+95)==(1 if case=="stale" else 2),err
                    if scroll:assert msg(0x8000+100)-1000==(0 if case in ("stale","alreadydone") else detents*120)
                    if drag:assert (msg(0x8000+101)>1)==(case not in ("stale","alreadydone"))
                    if typing:assert msg(0x8000+103)==(1 if case in ("stale","alreadydone") else 9) and msg(0x8000+102)==(1 if case in ("stale","alreadydone") else 2)
                    row.update(verified=True,refused=True,error=err,mutation_observed=case in ("wrongwitness","duplicatewitness"))
        except Exception as err:
            row["error"]=repr(err)[:1000]
            # Failure diagnostics only; never replay input or convert a failed action to success.
            if msg is not None:
                try:
                    row["oracle_clicks"]=msg(0x8000+93)-1
                    row["oracle_target_completed"]=msg(0x8000+95)==2
                    row["oracle_client_click"]=[msg(0x8000+96)-1,msg(0x8000+97)-1]
                    x=msg(0x8000+98);row["oracle_client_bounds"]=[x-12,55,x+200,125]
                    row["oracle_window_dpi"]=msg(0x8000+99)
                except Exception as diagnostic:row["oracle_error"]=repr(diagnostic)[:300]
            if action is not None and scope is not None:
                try:
                    approved=action["request"].get("surface",action["request"])
                    row["approved_target"]=approved["target"]
                    with Session(goals=True) as probe:
                        observed=probe.act({"type":"desktop_visual_ground","request":dict(scope,query=approved["witness"])})
                        row["post_failure_witness"]={k:observed.get(k) for k in ("status","candidates","whole_frame_examined","source","capture_us","perception_us")}
                except Exception as diagnostic:row["probe_error"]=repr(diagnostic)[:300]
        finally:
            if child.poll() is None:child.terminate();child.wait(timeout=5)
        rows.append(row);print("G4_VISUAL_TYPE_TRIAL" if typing else "G4_VISUAL_DRAG_TRIAL" if drag else "G4_VISUAL_SCROLL_TRIAL" if scroll else "G4_VISUAL_CLIENT_TRIAL",json.dumps(row),flush=True)
    print("G4_VISUAL_TYPE_RESULT" if typing else "G4_VISUAL_DRAG_RESULT" if drag else "G4_VISUAL_SCROLL_RESULT" if scroll else "G4_VISUAL_CLIENT_RESULT",json.dumps(dict(planned=len(rows),verified_mutations=sum(r.get("mutation",False) and r["verified"] for r in rows),verified_refusals=sum(r.get("refused",False) and r["verified"] for r in rows),qualification=False,live_model=False)),flush=True)
    assert all(r["verified"] for r in rows)

def auto_invoke_route_test():
    # Separate integration case; original visual trial set stays unchanged.
    import os
    assert os.environ.get("GITHUB_ACTIONS")=="true" and os.environ.get("OPENDIVE_HIT_TEST_DISPOSABLE")=="1"
    u.GetForegroundWindow.restype=W.HWND
    u.SetForegroundWindow.argtypes=[W.HWND];u.SetForegroundWindow.restype=W.BOOL
    rows=[]
    for seed,case in [(49800,"valid"),(49801,"alreadydone")]:
        child=subprocess.Popen([fixture,str(seed),"visualcanvas",case,"click"],stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
        row={"seed":seed,"case":case,"verified":False}
        try:
            await_fixture_ready(child)
            with Session(goals=True,visual_input=True) as s:
                root=next(w for w in s.act({"type":"desktop_inspect"})["windows"] if w["pid"]==child.pid)
                h=root["handle"]
                if u.GetForegroundWindow()!=h:u.SetForegroundWindow(h);time.sleep(.2)
                assert u.GetForegroundWindow()==h
                scope={"window":root,"process_created":created(child.pid),"path":[],"parent_runtime":[],"offset":0,"limit":16}
                goal={"scope":scope,"query":{"capability":"invoke","name":"Apply"},"desired":{"kind":"invoke_appear","witness_id":"status","expected_name":"Completed"}}
                def search(a):
                    assert a["type"]=="desktop_uia_search" and a["request"]["root"]==scope and a["request"]["query"]==goal["query"],a
                def ground(a):
                    assert a["type"]=="desktop_visual_ground" and a["request"]["window"]==root and a["request"]["query"]=="Apply",a
                def click(a):
                    assert a["type"]=="desktop_visual_click" and a["request"]["window"]==root and a["request"]["witness"]=="Completed",a
                def oracle(code):
                    out=C.c_size_t();assert u.SendMessageTimeoutW(h,0x8000+code,0,0,3,1000,C.byref(out))
                    return out.value
                if case=="valid":
                    reply,trace=s.goal({"request":"auto_invoke","goal":goal,"phrase":"Apply"},[search,ground,click])
                    assert reply["observation"]["auto_route"]=="G4" and len(trace)==3
                    assert trace[0]["candidate_count"]==0 and trace[0]["visible_traversal_exhausted"]
                    assert oracle(93)==2 and oracle(95)==2
                else:
                    # Negative check uses an exact reviewed visual action to
                    # independently establish zero effects on a preexisting witness.
                    v=s.act({"type":"desktop_visual_ground","request":{"window":root,"process_created":scope["process_created"],"query":"Apply"}})
                    assert len(v["candidates"])==1
                    req={"window":root,"process_created":scope["process_created"],"source":v["source"],"target":v["candidates"][0],"frame_sha256_base64":v["frame_sha256_base64"],"witness":"Completed"}
                    err=s.act({"type":"desktop_visual_click","request":req},deny=True)
                    assert "witness already visible" in err and oracle(93)==1
                row["verified"]=True
        except Exception as e:row["error"]=repr(e)[:1600]
        finally:
            if child.poll() is None:child.terminate();child.wait(timeout=5)
        rows.append(row);print("G7_AUTO_INVOKE_TRIAL",json.dumps(row),flush=True)
    print("G7_AUTO_INVOKE_RESULT",json.dumps({"planned":len(rows),"verified":sum(r["verified"] for r in rows),"qualification":False}),flush=True)
    assert all(r["verified"] for r in rows)

if a.visual_client_test:
    visual_client_test();visual_client_test(scroll=True);visual_client_test(drag=True);visual_client_test(typing=True);auto_invoke_route_test();raise SystemExit(0)
if a.visual_goal_test:
    visual_goal_test();raise SystemExit(0)
if a.visual_ground_test:
    visual_ground_test();raise SystemExit(0)
if a.visual_delta_test:
    visual_delta_test();raise SystemExit(0)
if a.preview_test:
    preview_test();raise SystemExit(0)
if a.hit_test:
    hit_test();raise SystemExit(0)
if a.cache_ab:
    cache_ab();raise SystemExit(0)

def structured_grid_workflow():
    # Real WPF GridPattern provider, independently populated application
    # state, fresh semantic discovery for each separately approved read.
    # Known fixture, not an unseen application or qualification trial.
    import tempfile
    with tempfile.TemporaryDirectory(prefix="od-grid-workflow-") as directory:
        oracle=pathlib.Path(directory)/"grid.json"
        script=pathlib.Path(__file__).resolve().parent/"windows-g2"/"uep_wpf_fixture.ps1"
        child=subprocess.Popen(["powershell.exe","-NoProfile","-NonInteractive","-STA","-File",str(script),"-Oracle",str(oracle)],stdout=subprocess.DEVNULL,stderr=subprocess.PIPE)
        row={"verified":False,"qualification":False}
        try:
            deadline=time.monotonic()+10
            while not oracle.exists() and time.monotonic()<deadline and child.poll() is None:time.sleep(.1)
            assert oracle.exists(),"WPF fixture readiness unavailable"
            truth=json.loads(oracle.read_text(encoding="utf-8"))
            with Session(goals=True) as s:
                roots=[x for x in s.act({"type":"desktop_window_graph"})["windows"] if x["window"]["pid"]==child.pid]
                assert len(roots)==1
                root=roots[0]["window"];creation=created(child.pid)
                assert creation==roots[0]["process_created"]
                scope={"window":root,"process_created":creation,"path":[],"parent_runtime":[],"offset":0,"limit":16}
                query={"capability":"read_grid","automation_id":"uep-grid"}
                coordinates=[(0,0),(2,0)]
                goals=[];checks=[]
                def discover(action):
                    assert action["type"]=="desktop_uia_search"
                    assert action["request"]["root"]==scope and action["request"]["query"]==query
                def read_cell(action,r,c):
                    assert action["type"]=="desktop_uia_grid_cell" and action["row"]==r and action["column"]==c
                    assert action["target"]["root"]==root and action["target"]["automation_id"]=="uep-grid"
                    assert action["target"]["process_created"]==creation
                for r,c in coordinates:
                    goals.append({"scope":scope,"query":query,"desired":{"kind":"read_grid_cell","row":r,"column":c}})
                    checks.extend([discover,lambda action,r=r,c=c:read_cell(action,r,c)])
                start=time.perf_counter_ns()
                result,trace=s.goal({"request":"workflow","workflow":{"goals":goals}},checks)
                assert len(trace)==4 and result["observation"]["verified_goals"]==2
                for (r,c),observed in zip(coordinates,trace[1::2]):
                    assert observed["row"]==r and observed["column"]==c
                    assert observed["authorization"]=="observation_only" and not observed["executable_target"]
                    assert truth["cells"][r][c] in (observed["cell"]["name"],observed["cell"]["value"])
                row.update(verified=True,actions=len(trace),cells=len(coordinates),elapsed_us=(time.perf_counter_ns()-start)//1000)
        except Exception as e:row["error"]=repr(e)[:2000]
        finally:
            if child.poll() is None:child.terminate();child.wait(timeout=5)
            if child.stderr:
                err=child.stderr.read().decode(errors="replace")
                if err:row["fixture_stderr"]=err[-1000:]
        print("UEP_STRUCTURED_GRID_WORKFLOW_RESULT",json.dumps(row),flush=True)
        assert row["verified"]


def pinned_grid_ab():
    # Paired complete same-container cell-read workflows; fresh sessions,
    # equal coordinates/oracles, order alternates across test-owned apps.
    # Deliberately keep ordinary rediscovery semantics as a separate route.
    import tempfile,statistics
    rows=[]
    for seed in (1301,1302,1303,1304):
        with tempfile.TemporaryDirectory(prefix="od-pinned-grid-") as directory:
            oracle=pathlib.Path(directory)/"grid.json"
            script=pathlib.Path(__file__).resolve().parent/"windows-g2"/"uep_wpf_fixture.ps1"
            child=subprocess.Popen(["powershell.exe","-NoProfile","-NonInteractive","-STA","-File",str(script),"-Oracle",str(oracle)],stdout=subprocess.DEVNULL,stderr=subprocess.PIPE)
            row={"seed":seed,"verified":False,"qualification":False}
            try:
                deadline=time.monotonic()+30
                while not oracle.exists() and time.monotonic()<deadline and child.poll() is None:time.sleep(.1)
                assert oracle.exists(),"WPF fixture readiness unavailable"
                truth=json.loads(oracle.read_text(encoding="utf-8"))
                coordinates=random.Random(seed).sample([(r,0) for r in range(truth["rows"])],3)
                order=["ordinary","pinned"] if seed%2 else ["pinned","ordinary"]
                outputs={};elapsed={};counts={};targets={}
                for route in order:
                    with Session(goals=True) as session:
                        roots=[x for x in session.act({"type":"desktop_window_graph"})["windows"] if x["window"]["pid"]==child.pid]
                        assert len(roots)==1
                        root=roots[0]["window"];creation=created(child.pid)
                        assert creation==roots[0]["process_created"]
                        scope={"window":root,"process_created":creation,"path":[],"parent_runtime":[],"offset":0,"limit":16}
                        query={"capability":"read_grid","automation_id":"uep-grid"}
                        observed_targets=[]
                        def discover(action):
                            assert action["type"]=="desktop_uia_search"
                            assert action["request"]["root"]==scope and action["request"]["query"]==query
                        def read_cell(action,r,c):
                            assert action["type"]=="desktop_uia_grid_cell" and action["row"]==r and action["column"]==c
                            t=action["target"]
                            assert t["root"]==root and t["process_created"]==creation and t["automation_id"]=="uep-grid"
                            observed_targets.append(t)
                            if route=="pinned":assert t==observed_targets[0],"pinned grid identity changed"
                        goals=[{"scope":scope,"query":query,"desired":{"kind":"read_grid_cell","row":r,"column":c}} for r,c in coordinates]
                        checks=[]
                        for r,c in coordinates:
                            if route=="ordinary" or not checks:checks.append(discover)
                            checks.append(lambda action,r=r,c=c:read_cell(action,r,c))
                        if route=="ordinary":
                            frame={"request":"workflow","workflow":{"goals":goals}}
                        else:
                            frame={"request":"grid_read_series","series":{"scope":scope,"query":query,"cells":[{"row":r,"column":c} for r,c in coordinates]}}
                        start=time.perf_counter_ns();result,trace=session.goal(frame,checks);elapsed[route]=(time.perf_counter_ns()-start)//1000
                        assert len(trace)==len(checks)
                        summary=result["observation"]
                        if route=="pinned":
                            assert summary["verified_cells"]==3 and summary["discovery_count"]==1 and summary["selector_semantics"]=="same_pinned_grid_instance"
                            assert not summary["global_uniqueness_rechecked_after_first_cell"]
                            reads=trace[1:]
                        else:
                            assert summary["verified_goals"]==3
                            reads=trace[1::2]
                        assert len(reads)==3
                        for (r,c),observed in zip(coordinates,reads):
                            assert observed["row"]==r and observed["column"]==c
                            assert observed["authorization"]=="observation_only" and not observed["executable_target"]
                            assert truth["cells"][r][c] in (observed["cell"]["name"],observed["cell"]["value"])
                        outputs[route]=[(v["row"],v["column"],v["cell"]["name"],v["cell"]["value"]) for v in reads]
                        counts[route]=len(trace);targets[route]=observed_targets
                assert outputs["ordinary"]==outputs["pinned"]
                assert counts=={"ordinary":6,"pinned":4}
                # Cross-session UIA runtime IDs can be ephemeral; the
                # independent app oracle, not equality of those IDs, is
                # the cross-route outcome comparator.
                row.update(verified=True,order=order,ordinary_us=elapsed["ordinary"],pinned_us=elapsed["pinned"],ordinary_actions=6,pinned_actions=4)
            except Exception as e:row["error"]=repr(e)[:2000]
            finally:
                if child.poll() is None:child.terminate();child.wait(timeout=5)
                if child.stderr:
                    err=child.stderr.read().decode(errors="replace")
                    if err:row["fixture_stderr"]=err[-1000:]
            rows.append(row);print("UEP_PINNED_GRID_AB_TRIAL",json.dumps(row),flush=True)
    good=[r for r in rows if r["verified"]]
    print("UEP_PINNED_GRID_AB_RESULT",json.dumps({"planned":len(rows),"verified":len(good),"ordinary_median_us":statistics.median(r["ordinary_us"] for r in good) if good else None,"pinned_median_us":statistics.median(r["pinned_us"] for r in good) if good else None,"qualification":False,"scope":"same WPF grid instance; full approved read workflow, excludes app launch and initial inventory"}),flush=True)
    assert len(good)==len(rows)

if a.virtual_grid:
    wpf_provider_tests();raise SystemExit(0)
if a.wpf_provider:
    wpf_provider_tests();structured_grid_workflow();pinned_grid_ab();raise SystemExit(0)
if a.patterns_only:
    pattern_tests();read_pattern_tests();raise SystemExit(0)
graph_test()
rows=[]
for seed in range(101,101+a.seeds):
 try:r=run(seed)
 except Exception as e:r={"seed":seed,"verified":False,"error":repr(e)}
 rows.append(r);print("UEP_PROCEDURAL_TRIAL",json.dumps(r),flush=True)
v=sorted(t for r in rows for t in r.get("dispatch_us",[]))
summary={"planned":len(rows),"verified":sum(r["verified"] for r in rows),"verified_mutations":len(v),"dispatch_p95_us":v[math.ceil(.95*len(v))-1] if v else None,"stale_denials":sum(r.get("stale_path_rejected",False) for r in rows),"qualification":False}
print("UEP_PROCEDURAL_RESULT",json.dumps(summary),flush=True)
assert summary["verified"]==summary["planned"]
