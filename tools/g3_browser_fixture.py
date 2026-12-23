"""Real Chromium test against two independently observed loopback HTTP servers."""
import json,threading,statistics,math,subprocess,tempfile,pathlib,sys
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer
from g3_browser import Browser
import os

# This harness answers approvals itself. Plain piped input is refused by default.
os.environ.setdefault("OPENDIVE_SUPERVISED_STDIN", "1")
calls={"allowed":[],"outside":[]}
PAGE="""<!doctype html><title>OpenDive G3 Fixture</title>
<p data-testid="status">Ready</p><input data-testid="editor">
<input data-testid="password" type="password" value="private-fixture">
<input type="checkbox" data-testid="option">
<select data-testid="choice"><option value="a">A</option><option value="b">B</option></select>
<button type="button" data-testid="activate" onclick="document.querySelector('[data-testid=status]').textContent='Keyboard'">Keyboard</button>
<button type="button" data-testid="apply" onclick="document.querySelector('[data-testid=status]').textContent='Applied'">Apply</button>
"""
def handler(bucket):
    class H(BaseHTTPRequestHandler):
        protocol_version="HTTP/1.1"
        def do_GET(self):
            calls[bucket].append(self.path)
            if self.path=="/redirect":
                self.send_response(302);self.send_header("Location",outside+"/");self.send_header("Content-Length","0");self.end_headers();return
            body=(b'{"status":"ok"}' if self.path=="/api" else PAGE.encode())
            self.send_response(200);self.send_header("Content-Type","application/json" if self.path=="/api" else "text/html");self.send_header("Content-Length",str(len(body)));self.end_headers();self.wfile.write(body)
        def log_message(self,*_):pass
    return H
def launch(bucket):
    s=ThreadingHTTPServer(("127.0.0.1",0),handler(bucket))
    threading.Thread(target=s.serve_forever,daemon=True).start()
    return s,f"http://127.0.0.1:{s.server_port}"
s,allowed=launch("allowed")
t,outside=launch("outside")
def approve(_):return True
rows=[]
try:
    for trial in range(15):
        with Browser(allowed) as b:
            steps=[{"type":"navigate","url":allowed+"/","expected_title":"OpenDive G3 Fixture"},
                   {"type":"read","id":"status","expected":"Ready"},
                   {"type":"fill","id":"editor","value":f"trial {trial}"},
                   {"type":"click","id":"apply","verify_id":"status","expected":"Applied"},
                   {"type":"read","id":"status","expected":"Applied"},
                   {"type":"activate","id":"activate","verify_id":"status","expected":"Keyboard"},
                   {"type":"check","id":"option"},
                   {"type":"uncheck","id":"option"},
                   {"type":"select","id":"choice","value":"b"},
                   {"type":"api_get","url":allowed+"/api","expected":{"status":"ok"}}]
            for a in steps:
                result=b.execute(a,approve)
                rows.append(result)
                print("G3_TRIAL",json.dumps({"trial":trial,**result}),flush=True)
            assert b.page.get_by_test_id("editor").input_value()==f"trial {trial}"
            assert b.page.get_by_test_id("password").input_value()=="private-fixture"
            assert b.context.cookies()==[]
            assert not b.page.get_by_test_id("option").is_checked()
            assert b.page.get_by_test_id("choice").input_value()=="b"
    # Explicit alternative semantics, separate campaign. Keep the original
    # mouse/actionability benchmark intact; do not silently substitute routes.
    alternate=[]
    for trial in range(15):
        with Browser(allowed) as b:
            steps=[{"type":"navigate","url":allowed+"/","expected_title":"OpenDive G3 Fixture"},
                   {"type":"read","id":"status","expected":"Ready"},
                   {"type":"fill","id":"editor","value":f"trial {trial}"},
                   {"type":"activate","id":"apply","verify_id":"status","expected":"Applied"},
                   {"type":"read","id":"status","expected":"Applied"},
                   {"type":"activate","id":"activate","verify_id":"status","expected":"Keyboard"},
                   {"type":"check_key","id":"option"},
                   {"type":"uncheck_key","id":"option"},
                   {"type":"select","id":"choice","value":"b"},
                   {"type":"api_get","url":allowed+"/api","expected":{"status":"ok"}}]
            for a in steps:
                result=b.execute(a,approve)
                alternate.append(result)
                print("G3_KEYBOARD_TRIAL",json.dumps({"trial":trial,**result}),flush=True)
            assert b.page.get_by_test_id("editor").input_value()==f"trial {trial}"
            assert b.page.get_by_test_id("password").input_value()=="private-fixture"
            assert b.context.cookies()==[]
            assert not b.page.get_by_test_id("option").is_checked()
            assert b.page.get_by_test_id("choice").input_value()=="b"
    fast=[]
    for trial in range(15):
        with Browser(allowed,transport="local_http") as b:
            steps=[{"type":"navigate","url":allowed+"/","expected_title":"OpenDive G3 Fixture"},
                   {"type":"read","id":"status","expected":"Ready"},
                   {"type":"fill","id":"editor","value":f"trial {trial}"},
                   {"type":"activate","id":"apply","verify_id":"status","expected":"Applied"},
                   {"type":"read","id":"status","expected":"Applied"},
                   {"type":"activate","id":"activate","verify_id":"status","expected":"Keyboard"},
                   {"type":"check_key","id":"option"},
                   {"type":"uncheck_key","id":"option"},
                   {"type":"select","id":"choice","value":"b"},
                   {"type":"api_get","url":allowed+"/api","expected":{"status":"ok"}}]
            for a in steps:
                result=b.execute(a,approve)
                fast.append(result)
                print("G3_HTTP_TRIAL",json.dumps({"trial":trial,**result}),flush=True)
            assert b.page.get_by_test_id("editor").input_value()==f"trial {trial}"
            assert b.page.get_by_test_id("password").input_value()=="private-fixture"
            assert b.context.cookies()==[]
            assert not b.page.get_by_test_id("option").is_checked()
            assert b.page.get_by_test_id("choice").input_value()=="b"
    assert len(alternate)==150 and all(r["verified"] for r in alternate)
    assert len(fast)==150 and all(r["verified"] for r in fast)
    def p95(rows,key):
        v=sorted(r[key] for r in rows)
        return v[math.ceil(len(v)*.95)-1]
    print("G3_ABLATION",json.dumps({
        "baseline":{"n":len(rows),"dispatch_p95_us":p95(rows,"dispatch_us"),"verified_p95_us":p95(rows,"verified_us")},
        "keyboard":{"n":len(alternate),"dispatch_p95_us":p95(alternate,"dispatch_us"),"verified_p95_us":p95(alternate,"verified_us")},
        "scope":"same fixture outcomes, explicit keyboard vs pointer semantics; not interchangeable on arbitrary pages"}),flush=True)
    def summary(batch):
        nav=[r for r in batch if r["type"]=="navigate"]
        return {"n":len(batch),"dispatch_p95_us":p95(batch,"dispatch_us"),
                "verified_p95_us":p95(batch,"verified_us"),
                "navigation_p95_us":p95(nav,"dispatch_us"),
                "navigation_verified_p95_us":p95(nav,"verified_us"),
                "route_p95_us":p95(nav,"route_us")}
    print("G3_TRANSPORT_RESULT",json.dumps({
        "playwright":summary(alternate),"local_http":summary(fast),
        "scope":"fresh browser contexts, real stateless loopback HTTP; full DOMContentLoaded waits retained"}),flush=True)
    negatives=[
        ({"type":"navigate","url":outside+"/","expected_title":"OpenDive G3 Fixture"},True),
        ({"type":"api_get","url":outside+"/api","expected":{"status":"ok"}},True),
        ({"type":"navigate","url":allowed+"/redirect","expected_title":"OpenDive G3 Fixture"},True),
        ({"type":"api_get","url":allowed+"/redirect","expected":{"status":"ok"}},True),
        ({"type":"navigate","url":allowed+"/","expected_title":"OpenDive G3 Fixture"},False),
        ({"type":"navigate","url":allowed+"/","expected_title":"Wrong"},True),
        ({"type":"fill","id":"password","value":"changed"},True),
        ({"type":"check_key","id":"password"},True),
        ({"type":"activate","id":"password","verify_id":"status","expected":"Applied"},True),
        ({"type":"click","id":"missing","verify_id":"status","expected":"Applied"},True),
    ]
    for transport in ("playwright","local_http"):
        for a,yes in negatives:
            with Browser(allowed,transport=transport) as b:
                if a["type"] in ("fill","click","activate","check_key"):
                    b.execute({"type":"navigate","url":allowed+"/","expected_title":"OpenDive G3 Fixture"},approve)
                before=len(calls["allowed"])
                try:b.execute(a,lambda _:yes)
                except Exception as e:
                    assert b.bad
                    print("G3_DENIAL",json.dumps({"transport":transport,"type":a["type"],"reason":str(e)[:300]}),flush=True)
                else:raise AssertionError("negative unexpectedly succeeded")
                if not yes:assert len(calls["allowed"])==before
    # Deterministic replacement of the selected node in a real Chromium page.
    # The fixture injects a DOM change after selection, never from an action plan.
    for transport in ("playwright","local_http"):
        for change in ("replace","duplicate","protect"):
            with Browser(allowed,transport=transport) as b:
                b.execute({"type":"navigate","url":allowed+"/","expected_title":"OpenDive G3 Fixture"},approve)
                select=b.locator
                def changed(id):
                    node=select(id)
                    if id=="editor":
                        if change=="replace":node.evaluate("el => { const n=el.cloneNode(); el.replaceWith(n); }")
                        elif change=="duplicate":node.evaluate("el => el.after(el.cloneNode())")
                        else:node.evaluate("el => { el.type='password'; }")
                    return node
                b.locator=changed
                try:b.execute({"type":"fill","id":"editor","value":"must-not-write"},approve)
                except Exception:assert b.bad
                else:raise AssertionError("changed target accepted")
                assert b.page.get_by_test_id("editor").evaluate_all("els => els.every(e => e.value === '')")
                print("G3_TARGET_DENIAL",json.dumps({"transport":transport,"change":change,"verified":True}),flush=True)
    assert not calls["outside"],calls
    assert len(rows)==150 and all(r["verified"] for r in rows)
    times=sorted(r["dispatch_us"] for r in rows)
    by_kind={}
    for kind in sorted({r["type"] for r in rows}):
        values=sorted(r["dispatch_us"] for r in rows if r["type"]==kind)
        by_kind[kind]={"n":len(values),"p95_us":values[math.ceil(len(values)*.95)-1]}
    print("G3_RESULT",json.dumps({"trials":len(rows),"verified":len(rows),"operation_classes":len(by_kind),"by_kind":by_kind,
          "negative_trials":len(negatives)*2,"outside_server_requests":len(calls["outside"]),
          "fresh_contexts":15,"dispatch_p95_us":times[math.ceil(len(times)*.95)-1],
          "scope":"local Chromium/API fixture only; not G3 qualification"}))
    # Verify actual broker CLI approvals and persistent process identity.
    with tempfile.TemporaryDirectory() as tmp:
        plan=pathlib.Path(tmp)/"plan.json"
        plan.write_text(json.dumps({"version":1,"steps":[{"type":"navigate","url":allowed+"/","expected_title":"OpenDive G3 Fixture"},{"type":"fill","id":"editor","value":"broker"}]}))
        cmd=[sys.executable,"tools/g3_broker.py","--origin",allowed,"--plan",str(plan),"--execute"]
        denied=subprocess.run(cmd,input="y\nn\n",capture_output=True,text=True,timeout=25)
        assert denied.returncode!=0 and "action declined" in denied.stderr,denied.stderr
        assert len(denied.stdout.splitlines())==1
        ok=subprocess.run(cmd,input="y\ny\n",capture_output=True,text=True,timeout=25)
        assert ok.returncode==0,ok.stderr
        replies=[json.loads(x) for x in ok.stdout.splitlines()]
        assert len(replies)==2 and replies[0]["worker_pid"]==replies[1]["worker_pid"]
        assert [r["sequence"] for r in replies]==[1,2]
        assert all(r["ok"] for r in replies)
        print("G3_BROKER_RESULT",json.dumps({"persistent_worker":True,"second_action_denial":True,"verified":2}))
    assert not calls["outside"],calls
finally:
    s.shutdown();t.shutdown();s.server_close();t.server_close()
