"""Interactive broker regression, not an AI benchmark or qualification.
Uses randomly assigned HTML IDs, real Chromium, and a separate HTTP oracle.
"""
import argparse, json, pathlib, queue, random, subprocess, sys, threading, time, tempfile, traceback
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import urlsplit, parse_qs

def run(binary, seed, deny=False, semantic=False, ambiguous=False, transition=None):
    rng=random.Random(seed)
    ids={k:f"node_{rng.randrange(100000000):08}" for k in ("input","status","button","duplicate","password")}
    canary="PRIVATE_G3_SESSION_CANARY"
    state={"commits":[],"outside":[]}
    class Outside(BaseHTTPRequestHandler):
        def do_GET(self):
            state["outside"].append(self.path)
            self.send_response(200);self.send_header("Content-Length","0");self.end_headers()
        def log_message(self,*_):pass
    outside=ThreadingHTTPServer(("127.0.0.1",0),Outside)
    class Handler(BaseHTTPRequestHandler):
        protocol_version="HTTP/1.1"
        def do_GET(self):
            path=urlsplit(self.path)
            if path.path=="/":
                if semantic:
                    controls='<label>Project name <input type="text"></label><button type="button">Apply project name</button><output>Not applied</output>'
                    if ambiguous:controls+='<button type="button">Apply project name</button>'
                    field_js="document.querySelector('input[type=text]')"
                    button_js="document.querySelector('button')"
                    status_js="document.querySelector('output')"
                else:
                    controls=f'<label for="{ids["input"]}">Project name</label><input id="{ids["input"]}" type="text"><button id="{ids["button"]}" type="button">Apply project name</button><output id="{ids["status"]}">Not applied</output>'
                    field_js=f"document.getElementById('{ids['input']}')"
                    button_js=f"document.getElementById('{ids['button']}')"
                    status_js=f"document.getElementById('{ids['status']}')"
                replace_js=""
                if transition:
                    # Preserve exact selector while replacing both action
                    # and outcome nodes in a real browser event.
                    replace_js=f"""const prior={status_js};const next=prior.cloneNode(true);
 next.textContent={'"Wrong outcome"' if transition=="wrong" else "'Applied '+v"};
 prior.replaceWith(next);
 {button_js}.replaceWith({button_js}.cloneNode(true));
 {"next.after(next.cloneNode(true));" if transition=="duplicate" else ""}"""
                raw=f"""<!doctype html><html><head><title>Live form {seed}</title></head>
<body>{controls}
<input id="{ids['password']}" type="password" value="{canary}">
<input type="hidden" name="secret" value="{canary}">
<span id="{ids['duplicate']}">duplicate one</span><span id="{ids['duplicate']}">duplicate two</span>
<script>
{button_js}.addEventListener('click',async()=>{{
 const v={field_js}.value;
 {status_js}.textContent='Applied '+v;
 {replace_js}
 await fetch('/commit?name='+encodeURIComponent(v));
}});
</script></body></html>""".encode()
                media="text/html"
            elif path.path=="/commit":
                state["commits"].append(parse_qs(path.query).get("name",[""])[0])
                raw=b"ok";media="text/plain"
            else:raw=b"ok";media="text/plain"
            self.send_response(200);self.send_header("Content-Type",media);self.send_header("Content-Length",str(len(raw)));self.end_headers();self.wfile.write(raw)
        def log_message(self,*_):pass
    server=ThreadingHTTPServer(("127.0.0.1",0),Handler)
    for srv in (server,outside):threading.Thread(target=srv.serve_forever,daemon=True).start()
    origin=f"http://127.0.0.1:{server.server_port}"
    stderr=tempfile.TemporaryFile(mode="w+b")
    proc=subprocess.Popen([str(pathlib.Path(binary).resolve()),"browser","--origin",origin,"--python",sys.executable,"--session","--execute","--trusted-local-browser","--transport","local_http"],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=stderr,text=True,encoding="utf-8")
    q=queue.Queue()
    def pump():
        for line in proc.stdout:q.put(line)
        q.put(None)
    threading.Thread(target=pump,daemon=True).start()
    def diagnostic():
        stderr.seek(0);return stderr.read(4096).decode("utf-8","replace")
    def recv():
        line=q.get(timeout=25)
        if line is None:
            proc.wait(timeout=5)
            raise AssertionError("browser session ended: "+diagnostic())
        return json.loads(line)
    def send(line):proc.stdin.write(line+"\n");proc.stdin.flush()
    worker=None;steps=0
    def act(a,consent=True):
        nonlocal worker,steps
        send(json.dumps(a));p=recv()
        assert p["approval_required"] and p["action"]==a
        send("y" if consent else "n")
        if not consent:return
        r=recv();steps+=1
        assert r["ok"] and r["step"]==steps and r["observation"]["verified"]
        if worker is None:worker=r["worker_pid"]
        assert worker==r["worker_pid"]
        return r
    try:
        assert recv()["ready"]
        act({"type":"open","url":origin+"/"})
        observed=act({"type":"observe"})["observation"]
        assert observed["title"]==f"Live form {seed}" and observed["authorization"]=="observation_only"
        assert not observed["selector_uniqueness_verified"] and not observed["truncated"]
        assert canary not in json.dumps(observed)
        nodes=observed["nodes"]
        assert not any("dom_id:"+ids["password"] in n["selectors"] for n in nodes)
        def select(label,prefix):
            matches=[n for n in nodes if n["label"]==label]
            assert len(matches)==1, f"label {label!r} matches={len(matches)}; nodes={nodes!r}"
            return next(x for x in matches[0]["selectors"] if x.startswith(prefix))
        # Test-selected operations validate the interface, not intelligence.
        if semantic:
            field=select("Project name","label:")
            status=select("Not applied","unique_role:")
            if ambiguous:
                matches=[n for n in nodes if n["label"]=="Apply project name"]
                assert len(matches)==2 and all("role:button:Apply project name" in n["selectors"] for n in matches)
                # Explicitly approve a duplicate target to exercise worker-side
                # rejection, not merely test-harness or approval rejection.
                a={"type":"click","id":"role:button:Apply project name","verify_id":status,"expected":"Applied impossible"}
                send(json.dumps(a));p=recv();assert p["approval_required"] and p["action"]==a
                send("y")
                assert proc.wait(timeout=20)!=0 and state["commits"]==[]
                assert "missing or ambiguous semantic target" in diagnostic(), diagnostic()
                return {"verified":True,"ambiguous_denied":True,"semantic":True,"qualification":False}
            button=select("Apply project name","role:button:")
            assert not any(x.startswith(("dom_id:","name:")) for n in nodes if n["label"] in ("Project name","Apply project name","Not applied") for x in n["selectors"])
        else:
            field=select("Project name","dom_id:");button=select("Apply project name","dom_id:");status=select("Not applied","dom_id:")
        value=f"project-{seed}"
        act({"type":"fill","id":field,"value":value},consent=not deny)
        if deny:
            assert proc.wait(timeout=20)!=0 and state["commits"]==[]
            assert "browser action declined" in diagnostic(), diagnostic()
            return {"verified":True,"denial":True}
        if transition:
            action={"type":"click_transition","id":button,"verify_id":status,"before":"Not applied" if transition!="bad_before" else "Wrong prior","expected":"Applied "+value}
            if transition in ("wrong","duplicate","bad_before"):
                send(json.dumps(action));p=recv();assert p["approval_required"] and p["action"]==action
                send("y");assert proc.wait(timeout=20)!=0
                assert state["commits"]==([] if transition=="bad_before" else [value]),state
                assert not state["outside"]
                return {"verified":True,"transition":transition,"refused":True,"qualification":False}
            obs=act(action)["observation"]
            assert obs["scope_state_verified"] and not obs["additional_action_authorized"]
        else:act({"type":"click","id":button,"verify_id":status,"expected":"Applied "+value})
        updated=act({"type":"observe"})["observation"]
        assert any(n["label"]=="Applied "+value for n in updated["nodes"])
        final=act({"type":"finish"})
        assert final["context_closed"] and not final["observation"]["task_outcome_verified"]
        closed=recv();assert closed["session_closed"] and not closed["task_outcome_verified"]
        assert proc.wait(timeout=20)==0 and state["commits"]==[value] and state["outside"]==[]
        return {"verified":True,"semantic":semantic,"denial":False,"actions":steps,"independent_commits":len(state["commits"]),"qualification":False}
    finally:
        if proc.poll() is None:proc.kill();proc.wait(timeout=10)
        stderr.close()
        for srv in (server,outside):srv.shutdown();srv.server_close()

if __name__=="__main__":
    p=argparse.ArgumentParser();p.add_argument("--binary",required=True);a=p.parse_args()
    rows=[]
    for seed,deny,semantic,ambiguous in [(1901,False,False,False),(1902,False,False,False),(1903,False,False,False),(1904,True,False,False),(1905,False,True,False),(1906,False,True,False),(1907,False,True,True)]:
        row={"seed":seed,"verified":False}
        try:row.update(run(a.binary,seed,deny,semantic,ambiguous))
        except Exception as e:row["error"]=repr(e);row["traceback"]=traceback.format_exc(limit=8)[-4000:]
        rows.append(row);print("G3_LIVE_SESSION_TRIAL",json.dumps(row),flush=True)
    for seed,case in [(1910,"replace"),(1911,"replace"),(1912,"wrong"),(1913,"duplicate"),(1914,"bad_before")]:
        row={"seed":seed,"transition":case,"verified":False}
        try:row.update(run(a.binary,seed,semantic=seed==1911,transition=case))
        except Exception as e:row["error"]=repr(e);row["traceback"]=traceback.format_exc(limit=8)[-4000:]
        rows.append(row);print("G3_DOM_TRANSITION_TRIAL",json.dumps(row),flush=True)
    print("G3_LIVE_SESSION_RESULT",json.dumps({"planned":len(rows),"verified":sum(r["verified"] for r in rows),"qualification":False}),flush=True)
    assert all(r["verified"] for r in rows)
