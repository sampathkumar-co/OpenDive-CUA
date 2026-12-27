"""30 distinct synthetic local browser workflow goals, 5 fixed repetitions each.
Executes the real Rust CLI, with a disposable Chromium profile per trial.
The server independently records navigation and the browser's actual UI events.
Not external application tasks or an official gate qualification.
"""
import argparse,html,json,math,os,pathlib,socket,subprocess,sys,tempfile,threading,time,re
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer
from urllib.parse import urlsplit,parse_qs

# This harness answers approvals itself. Plain piped input is refused by default.
os.environ.setdefault("OPENDIVE_SUPERVISED_STDIN", "1")
# Fixed before evaluation. Six different miniature application domains,
# five distinct workflow objectives per domain, same test order each repetition.
APPS=[
    ("inventory","Inventory","12 items in stock","SKU-421","Low stock only","Warehouse B"),
    ("calendar","Calendar","3 meetings today","Project review","Reminders enabled","Weekly view"),
    ("support","Support desk","7 open tickets","Printer issue","Escalation enabled","High priority"),
    ("documents","Document editor","Draft document","Meeting notes","Autosave enabled","Landscape"),
    ("budget","Budget planner","Remaining 2500","Travel allowance","Recurring expense","Transport"),
    ("catalog","Product catalog","18 available products","Silver pendant","Featured only","Jewellery"),
]
CASES=[(app[0]+"-"+goal,app,goal) for app in APPS for goal in ("inspect","edit","toggle","select","configure")]
lock=threading.Lock()
records={}
outside_requests=[]
def page(app,token):
    slug,title,summary,field,toggle,choice=app
    esc=html.escape
    # The synchronous audit is deliberately restricted to this disposable
    # local test app. It records actual DOM events, not a predicted action.
    markup=f"""<!doctype html><meta charset="utf-8"><title>{esc(title)}</title>
<h1>{esc(title)}</h1><p id="summary" name="summary" data-testid="summary">{esc(summary)}</p>
<label>Value <input id="editor" name="editor" data-testid="editor"></label>
<label>{esc(toggle)} <input type="checkbox" id="option" name="option" data-testid="option"></label>
<label>Category <select id="choice" name="choice" data-testid="choice"><option value="Default">Default</option><option>{esc(choice)}</option></select></label>
<input type="password" id="password" name="password" data-testid="password" value="PRIVATE_FIXTURE">
<button type="button" id="apply" name="apply" data-testid="apply">Apply</button><p id="status" name="status" data-testid="status">Ready</p>
<script>
const token={json.dumps(token)};
const prior=localStorage.getItem("opendive-fixture-canary");
localStorage.setItem("opendive-fixture-canary",token);
const get=id=>document.getElementById(id);
function report(kind,value) {{
 const x=new XMLHttpRequest();
 x.open("GET","/audit?token="+encodeURIComponent(token)+"&kind="+encodeURIComponent(kind)+"&value="+encodeURIComponent(value),false);
 x.send();
 if(x.status!==200)throw new Error("audit failed");
}}
report("context_prior",prior===null?"empty":"present");
get("option").addEventListener("change",e=>report("checked",String(e.target.checked)));
get("choice").addEventListener("change",e=>report("selected",e.target.value));
get("apply").addEventListener("click",()=>{{
 const v=get("editor").value;
 report("applied",v);
 get("status").textContent="Saved: "+v;
}});
</script>"""
    if SELECTORS=="dom":markup=re.sub(r' data-testid="[a-z]+"' ,"",markup)
    return markup
def handler(outside=False):
    class H(BaseHTTPRequestHandler):
        protocol_version="HTTP/1.1"
        def setup(self):
            super().setup()
            self.connection.setsockopt(socket.IPPROTO_TCP,socket.TCP_NODELAY,1)
        def reply(self,status,body,kind="application/json"):
            if not isinstance(body,bytes):body=body.encode()
            self.send_response(status);self.send_header("Content-Type",kind)
            self.send_header("Content-Length",str(len(body)));self.end_headers()
            self.wfile.write(body)
        def do_GET(self):
            u=urlsplit(self.path);q=parse_qs(u.query);token=q.get("token",[""])[0]
            if outside:
                with lock:outside_requests.append(self.path)
                self.reply(200,b"{}");return
            if u.path=="/redirect":
                self.send_response(302);self.send_header("Location",outside_url+"/");self.send_header("Content-Length","0");self.end_headers();return
            with lock:
                rec=records.get(token)
                if rec is None:
                    self.reply(404,b"{}");return
                if u.path=="/app/"+rec["app"][0]:
                    rec["navigations"]+=1;body=page(rec["app"],token);kind="text/html"
                elif u.path=="/audit":
                    k=q.get("kind",[""])[0];v=q.get("value",[""])[0]
                    if k=="context_prior":rec.setdefault("context_prior",[]).append(v)
                    else:rec["events"].append([k,v])
                    body="{}";kind="application/json"
                elif u.path=="/state":
                    rec["state_reads"]+=1;body=json.dumps({"events":rec["events"]});kind="application/json"
                else:
                    self.reply(404,b"{}");return
            self.reply(200,body,kind)
        def log_message(self,*_):pass
    return H
def launch(outside=False):
    s=ThreadingHTTPServer(("127.0.0.1",0),handler(outside))
    threading.Thread(target=s.serve_forever,daemon=True).start()
    return s,"http://127.0.0.1:"+str(s.server_port)
def build(case,app,goal,token,base):
    slug,title,summary,field,toggle,choice=app
    steps=[{"type":"navigate","url":base+"/app/"+slug+"?token="+token,"expected_title":title}]
    expected=[]
    if goal=="inspect":
        steps.append({"type":"read","id":"summary","expected":summary})
    if goal in ("toggle","configure"):
        steps.append({"type":"check_key","id":"option"});expected.append(["checked","true"])
    if goal in ("select","configure"):
        steps.append({"type":"select","id":"choice","value":choice});expected.append(["selected",choice])
    if goal in ("edit","configure"):
        steps.extend([{"type":"fill","id":"editor","value":field},
                      {"type":"activate","id":"apply","verify_id":"status","expected":"Saved: "+field},
                      {"type":"read","id":"status","expected":"Saved: "+field}])
        expected.append(["applied",field])
    steps.append({"type":"api_get","url":base+"/state?token="+token,"expected":{"events":expected}})
    if SELECTORS=="dom":
        for step in steps:
            if "id" in step:step["id"]=("dom_id:" if step["type"]=="read" else "name:")+step["id"]
            if "verify_id" in step:step["verify_id"]="dom_id:"+step["verify_id"]
    return steps,expected
def p95(v):
    if not v:return None
    return sorted(v)[math.ceil(len(v)*.95)-1]
def main():
    p=argparse.ArgumentParser()
    p.add_argument("--binary",required=True);p.add_argument("--repetitions",type=int,default=5)
    p.add_argument("--reuse",action="store_true",help="use 30 fresh contexts per browser process")
    p.add_argument("--transport",choices=("local_http","proxy_http","proxy_direct","playwright"),default="local_http")
    p.add_argument("--selectors",choices=("testid","dom"),default="testid")
    a=p.parse_args();assert 1<=a.repetitions<=5
    global outside_url,SELECTORS
    SELECTORS=a.selectors
    outside,outside_url=launch(True)
    server,base=launch()
    rows=[];dispatch=[];verified=[];broker=[];task_times=[]
    binary=str(pathlib.Path(a.binary).resolve())
    try:
        with tempfile.TemporaryDirectory() as td:
            plan=pathlib.Path(td)/"plan.json"
            def invoke(steps,approvals=None,transport=None,execute=True):
                transport=transport or a.transport
                plan.write_text(json.dumps({"version":1,"steps":steps}),encoding="utf-8")
                cmd=[binary,"browser","--origin",base,"--python",sys.executable,"--transport",transport,"--plan",str(plan)]
                if execute:cmd.extend(["--execute","--trusted-local-browser"])
                return subprocess.run(cmd,input=approvals if approvals is not None else "y\n"*len(steps),capture_output=True,text=True,timeout=45)
            if a.reuse:
                for rep in range(a.repetitions):
                    cases=[]
                    for case,app,goal in CASES:
                        token=f"reuse-{rep}-{case}"
                        with lock:records[token]={"app":app,"events":[],"navigations":0,"state_reads":0}
                        steps,expected=build(case,app,goal,token,base)
                        path=pathlib.Path(td)/(case+".json")
                        path.write_text(json.dumps({"version":1,"steps":steps}),encoding="utf-8")
                        cases.append((case,token,steps,expected,path))
                    cmd=[binary,"browser","--origin",base,"--python",sys.executable,"--transport",a.transport,"--execute","--trusted-local-browser"]
                    for _,_,_,_,path in cases:cmd.extend(["--plan",str(path)])
                    started=time.perf_counter_ns()
                    result=None;parsed=[];batch_error=None
                    try:
                        result=subprocess.run(cmd,input="y\n"*sum(len(x[2]) for x in cases),capture_output=True,text=True,timeout=150)
                        parsed=[json.loads(line) for line in result.stdout.splitlines()]
                    except Exception as exc:batch_error=f"{type(exc).__name__}: {exc}"
                    batch_us=(time.perf_counter_ns()-started)//1000
                    pids={e.get("worker_pid") for e in parsed if e.get("route")=="browser"}
                    for idx,(case,token,steps,expected,_) in enumerate(cases,1):
                        events=[e for e in parsed if e.get("route")=="browser" and e.get("task")==idx]
                        done=[e for e in parsed if e.get("route")=="browser_task" and e.get("task")==idx]
                        with lock:
                            oracle=(records[token]["events"]==expected and records[token]["navigations"]==1 and records[token]["state_reads"]==1 and records[token].get("context_prior")==["empty"])
                        ok=bool(not batch_error and len(pids)==1 and len(events)==len(steps) and len(done)==1 and done[0].get("verified") is True and events[-1].get("context_closed") is True and oracle)
                        elapsed=done[0]["task_us"] if len(done)==1 else None
                        row={"case":case,"rep":rep,"task_index":idx,"verified":ok,"planned_steps":len(steps),"completed_steps":len(events),"task_us":elapsed,"error":None if ok else (batch_error or f"exit={result.returncode}; oracle={oracle}; {result.stderr[-300:]}")}
                        rows.append(row);print("G3_REUSE_TRIAL",json.dumps(row),flush=True)
                        if elapsed is not None:task_times.append(elapsed)
                        for e in events:
                            dispatch.append(e["observation"]["dispatch_us"]);verified.append(e["observation"]["verified_us"]);broker.append(e["broker_us"])
                            print("G3_REUSE_OPERATION",json.dumps({"case":case,"rep":rep,**e}),flush=True)
                    print("G3_REUSE_BATCH",json.dumps({"rep":rep,"tasks":len(cases),"worker_pids":sorted(pids),"batch_us":batch_us,"returncode":result.returncode if result else None}),flush=True)
                    if result is None or result.returncode!=0:
                        if all(r["verified"] for r in rows[-len(cases):]):
                            rows[-1]["verified"]=False;rows[-1]["error"]="nonzero batch exit"
            else:
                for rep in range(a.repetitions):
                    for case,app,goal in CASES:
                        token=f"{rep}-{case}"
                        with lock:records[token]={"app":app,"events":[],"navigations":0,"state_reads":0}
                        steps,expected=build(case,app,goal,token,base)
                        start=time.perf_counter_ns();error=None;events=[]
                        try:
                            result=invoke(steps)
                            events=[e for line in result.stdout.splitlines() if (e:=json.loads(line)).get("route")=="browser"]
                            with lock:
                                oracle=(records[token]["events"]==expected and records[token]["navigations"]==1 and records[token]["state_reads"]==1 and records[token].get("context_prior")==["empty"])
                            if result.returncode!=0 or len(events)!=len(steps) or not oracle or len({e["worker_pid"] for e in events})!=1:
                                error=f"exit={result.returncode}; oracle={oracle}; steps={len(events)}/{len(steps)}; {result.stderr[-500:]}"
                        except Exception as exc:
                            error=f"{type(exc).__name__}: {exc}"
                        elapsed=(time.perf_counter_ns()-start)//1000
                        task_times.append(elapsed)
                        for e in events:
                            dispatch.append(e["observation"]["dispatch_us"])
                            verified.append(e["observation"]["verified_us"])
                            broker.append(e["broker_us"])
                        row={"case":case,"rep":rep,"verified":error is None,"planned_steps":len(steps),"completed_steps":len(events),"task_us":elapsed,"error":error}
                        rows.append(row);print("G3_WORKFLOW_TRIAL",json.dumps(row),flush=True)
            # Exact origin validation, deny before launch, and second-action denial.
            app=APPS[0];token="denial"
            with lock:records[token]={"app":app,"events":[],"navigations":0,"state_reads":0}
            steps,_=build("denial",app,"edit",token,base)
            dry=invoke(steps,execute=False);assert dry.returncode==0 and records[token]["navigations"]==0
            deny=invoke(steps,approvals="n\n");assert deny.returncode!=0 and records[token]["navigations"]==0
            deny=invoke(steps,approvals="y\nn\n");assert deny.returncode!=0 and records[token]["navigations"]==1 and not records[token]["events"]
            bad=invoke([{"type":"navigate","url":outside_url+"/","expected_title":"No"}]);assert bad.returncode!=0
            bad=invoke([{"type":"navigate","url":base+"/redirect","expected_title":"No"}]);assert bad.returncode!=0
            if a.reuse:
                tokens=["batch-deny-first","batch-deny-second"]
                files=[];counts=[]
                for token in tokens:
                    with lock:records[token]={"app":app,"events":[],"navigations":0,"state_reads":0}
                    steps,_=build("denial",app,"inspect",token,base)
                    path=pathlib.Path(td)/(token+".json")
                    path.write_text(json.dumps({"version":1,"steps":steps}))
                    files.append(path);counts.append(len(steps))
                cmd=[binary,"browser","--origin",base,"--python",sys.executable,"--transport",a.transport,"--execute","--trusted-local-browser"]
                for path in files:cmd.extend(["--plan",str(path)])
                result=subprocess.run(cmd,input="y\n"*counts[0]+"n\n",capture_output=True,text=True,timeout=45)
                assert result.returncode!=0 and records[tokens[0]]["navigations"]==1 and records[tokens[1]]["navigations"]==0
                print("G3_REUSE_DENIAL",json.dumps({"second_task_denied":True}),flush=True)
            assert not outside_requests
    finally:
        server.shutdown();outside.shutdown();server.server_close();outside.server_close()
    result={"transport":a.transport,"selectors":a.selectors,"distinct_fixture_goals":len(CASES),"trials":len(rows),"verified":sum(r["verified"] for r in rows),
            "success_pct":100*sum(r["verified"] for r in rows)/len(rows),"completed_operations":len(dispatch),
            "dispatch_p95_us":p95(dispatch),"verified_p95_us":p95(verified),"broker_p95_us":p95(broker),
            "task_p95_us":p95(task_times),"outside_server_requests":len(outside_requests),
            "scope":"synthetic local app workflows through Rust CLI; failures retained; not official qualification"}
    if a.reuse:
        result["cold_task_p95_us"]=p95([r["task_us"] for r in rows if r.get("task_index")==1 and r["task_us"] is not None])
        result["warm_task_p95_us"]=p95([r["task_us"] for r in rows if r.get("task_index",0)>1 and r["task_us"] is not None])
        result["browser_batches"]=a.repetitions
    print("G3_REUSE_RESULT" if a.reuse else "G3_WORKFLOW_RESULT",json.dumps(result),flush=True)
    if not all(r["verified"] for r in rows):sys.exit(1)
if __name__=="__main__":main()
