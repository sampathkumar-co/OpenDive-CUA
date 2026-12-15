"""30 distinct synthetic local browser workflow goals, 5 fixed repetitions each.
Executes the real Rust CLI, with a disposable Chromium profile per trial.
The server independently records navigation and the browser's actual UI events.
Not external application tasks or an official gate qualification.
"""
import argparse,html,json,math,os,pathlib,socket,subprocess,sys,tempfile,threading,time
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer
from urllib.parse import urlsplit,parse_qs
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
    return f"""<!doctype html><meta charset="utf-8"><title>{esc(title)}</title>
<h1>{esc(title)}</h1><p data-testid="summary">{esc(summary)}</p>
<label>Value <input data-testid="editor"></label>
<label>{esc(toggle)} <input type="checkbox" data-testid="option"></label>
<label>Category <select data-testid="choice"><option value="Default">Default</option><option>{esc(choice)}</option></select></label>
<input type="password" data-testid="password" value="PRIVATE_FIXTURE">
<button type="button" data-testid="apply">Apply</button><p data-testid="status">Ready</p>
<script>
const token={json.dumps(token)};
const get=id=>document.querySelector('[data-testid="'+id+'"]');
function report(kind,value) {{
 const x=new XMLHttpRequest();
 x.open("GET","/audit?token="+encodeURIComponent(token)+"&kind="+encodeURIComponent(kind)+"&value="+encodeURIComponent(value),false);
 x.send();
 if(x.status!==200)throw new Error("audit failed");
}}
get("option").addEventListener("change",e=>report("checked",String(e.target.checked)));
get("choice").addEventListener("change",e=>report("selected",e.target.value));
get("apply").addEventListener("click",()=>{{
 const v=get("editor").value;
 report("applied",v);
 get("status").textContent="Saved: "+v;
}});
</script>"""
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
                    rec["events"].append([k,v]);body="{}";kind="application/json"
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
    return steps,expected
def p95(v):
    if not v:return None
    return sorted(v)[math.ceil(len(v)*.95)-1]
def main():
    p=argparse.ArgumentParser()
    p.add_argument("--binary",required=True);p.add_argument("--repetitions",type=int,default=5)
    a=p.parse_args();assert 1<=a.repetitions<=5
    global outside_url
    outside,outside_url=launch(True)
    server,base=launch()
    rows=[];dispatch=[];verified=[];broker=[];task_times=[]
    binary=str(pathlib.Path(a.binary).resolve())
    try:
        with tempfile.TemporaryDirectory() as td:
            plan=pathlib.Path(td)/"plan.json"
            def invoke(steps,approvals=None,transport="local_http",execute=True):
                plan.write_text(json.dumps({"version":1,"steps":steps}),encoding="utf-8")
                cmd=[binary,"browser","--origin",base,"--python",sys.executable,"--transport",transport,"--plan",str(plan)]
                if execute:cmd.extend(["--execute","--trusted-local-browser"])
                return subprocess.run(cmd,input=approvals if approvals is not None else "y\n"*len(steps),capture_output=True,text=True,timeout=45)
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
                            oracle=(records[token]["events"]==expected and records[token]["navigations"]==1 and records[token]["state_reads"]==1)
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
            assert not outside_requests
    finally:
        server.shutdown();outside.shutdown();server.server_close();outside.server_close()
    result={"distinct_fixture_goals":len(CASES),"trials":len(rows),"verified":sum(r["verified"] for r in rows),
            "success_pct":100*sum(r["verified"] for r in rows)/len(rows),"completed_operations":len(dispatch),
            "dispatch_p95_us":p95(dispatch),"verified_p95_us":p95(verified),"broker_p95_us":p95(broker),
            "task_p95_us":p95(task_times),"outside_server_requests":len(outside_requests),
            "scope":"synthetic local app workflows through Rust CLI; failures retained; not official qualification"}
    print("G3_WORKFLOW_RESULT",json.dumps(result),flush=True)
    if not all(r["verified"] for r in rows):sys.exit(1)
if __name__=="__main__":main()
