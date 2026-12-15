"""Real Chromium test against two independently observed loopback HTTP servers."""
import json,threading,statistics,math
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer
from g3_browser import Browser
calls={"allowed":[],"outside":[]}
PAGE="""<!doctype html><title>OpenDive G3 Fixture</title>
<p data-testid="status">Ready</p><input data-testid="editor">
<input data-testid="password" type="password" value="private-fixture">
<button data-testid="apply" onclick="document.querySelector('[data-testid=status]').textContent='Applied'">Apply</button>
"""
def handler(bucket):
    class H(BaseHTTPRequestHandler):
        def do_GET(self):
            calls[bucket].append(self.path)
            if self.path=="/redirect":
                self.send_response(302);self.send_header("Location",outside+"/");self.end_headers();return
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
    for trial in range(5):
        with Browser(allowed) as b:
            steps=[{"type":"navigate","url":allowed+"/","expected_title":"OpenDive G3 Fixture"},
                   {"type":"read","id":"status","expected":"Ready"},
                   {"type":"fill","id":"editor","value":f"trial {trial}"},
                   {"type":"click","id":"apply","verify_id":"status","expected":"Applied"},
                   {"type":"read","id":"status","expected":"Applied"},
                   {"type":"api_get","url":allowed+"/api","expected":{"status":"ok"}}]
            for a in steps:
                result=b.execute(a,approve)
                rows.append(result)
                print("G3_TRIAL",json.dumps({"trial":trial,**result}),flush=True)
            assert b.page.get_by_test_id("editor").input_value()==f"trial {trial}"
            assert b.page.get_by_test_id("password").input_value()=="private-fixture"
            assert b.context.cookies()==[]
    negatives=[
        ({"type":"navigate","url":outside+"/","expected_title":"OpenDive G3 Fixture"},True),
        ({"type":"api_get","url":outside+"/api","expected":{"status":"ok"}},True),
        ({"type":"navigate","url":allowed+"/redirect","expected_title":"OpenDive G3 Fixture"},True),
        ({"type":"api_get","url":allowed+"/redirect","expected":{"status":"ok"}},True),
        ({"type":"navigate","url":allowed+"/","expected_title":"OpenDive G3 Fixture"},False),
        ({"type":"navigate","url":allowed+"/","expected_title":"Wrong"},True),
        ({"type":"fill","id":"password","value":"changed"},True),
        ({"type":"click","id":"missing","verify_id":"status","expected":"Applied"},True),
    ]
    for a,yes in negatives:
        with Browser(allowed) as b:
            if a["type"] in ("fill","click"):
                b.execute({"type":"navigate","url":allowed+"/","expected_title":"OpenDive G3 Fixture"},approve)
            before=len(calls["allowed"])
            try:b.execute(a,lambda _:yes)
            except Exception as e:
                assert b.bad
                print("G3_DENIAL",json.dumps({"type":a["type"],"reason":str(e)[:300]}),flush=True)
            else:raise AssertionError("negative unexpectedly succeeded")
            if not yes:assert len(calls["allowed"])==before
    assert not calls["outside"],calls
    assert len(rows)==30 and all(r["verified"] for r in rows)
    times=sorted(r["dispatch_us"] for r in rows)
    print("G3_RESULT",json.dumps({"trials":len(rows),"verified":len(rows),"operation_classes":5,
          "negative_trials":len(negatives),"outside_server_requests":len(calls["outside"]),
          "fresh_contexts":5,"dispatch_p95_us":times[math.ceil(len(times)*.95)-1],
          "scope":"local Chromium/API fixture only; not G3 qualification"}))
finally:
    s.shutdown();t.shutdown();s.server_close();t.server_close()
