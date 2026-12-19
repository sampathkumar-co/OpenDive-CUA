"""Owned loopback browser tab lifecycle, document identity and context isolation."""
from contextlib import contextmanager
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory
from threading import Event, Thread

COOKIE = "opendive_tabs=disposable"

@contextmanager
def fixture():
    requests = []
    reloaded = Event()
    class Handler(BaseHTTPRequestHandler):
        def do_GET(self):
            member = self.headers.get("Cookie") == COOKIE
            requests.append((self.path, member))
            script = ""
            if self.path == "/login":
                title, text = "Sign in", "Signed"
                script = ('<a id="details" href="/private" target="_blank" rel="noopener">Open panel</a>'
                          '<a id="unsafe" href="/private" target="_blank">Other panel</a>'
                          '<a id="changed" href="/private" target="_blank" rel="noopener" '
                          'onclick="this.href=&quot;/unapproved&quot;">Changed panel</a>')
            elif self.path == "/private":
                title, text = "Workspace", "Member" if member else "Guest"
            elif self.path == "/unstable":
                title, text = "Unstable", "Reloadable"
                script = "<script>window.addEventListener('storage',()=>location.reload());</script>"
                if sum(path=="/unstable" for path,_ in requests)>1:
                    reloaded.set()
            elif self.path == "/signal":
                title, text = "Signal", "Signaled"
                script = "<script>localStorage.setItem('signal',String(Date.now()));</script>"
            elif self.path == "/confirm":
                if not reloaded.wait(timeout=1):
                    self.send_error(504)
                    return
                data = b'{"reloaded":true}'
                self.send_response(200)
                self.send_header("Content-Type","application/json")
                self.send_header("Content-Length",str(len(data)))
                self.end_headers()
                self.wfile.write(data)
                return
            else:
                self.send_error(404)
                return
            data=f"<!doctype html><title>{title}</title><main id=status>{text}</main>{script}".encode()
            self.send_response(200)
            if self.path=="/login":
                self.send_header("Set-Cookie",COOKIE+"; Path=/; HttpOnly; SameSite=Strict")
            self.send_header("Content-Type","text/html")
            self.send_header("Content-Length",str(len(data)))
            self.end_headers()
            self.wfile.write(data)

        def log_message(self,*_):
            pass

    with ThreadingHTTPServer(("127.0.0.1",0),Handler) as server:
        thread=Thread(target=server.serve_forever,daemon=True)
        thread.start()
        try:
            yield f"http://127.0.0.1:{server.server_port}",requests
        finally:
            server.shutdown()
            thread.join(timeout=4)


def run(binary, origin, plans, error=None):
    with TemporaryDirectory() as temp:
        cmd=[binary,"browser","--origin",origin,"--python",sys.executable,
             "--transport","playwright","--execute","--trusted-local-browser"]
        for index,steps in enumerate(plans):
            path=Path(temp)/f"case-{index}.json"
            path.write_text(json.dumps({"version":1,"steps":steps}),encoding="utf-8")
            cmd.extend(["--plan",str(path)])
        output=subprocess.run(cmd, input="y\n"*sum(map(len, plans)), capture_output=True,
                              text=True, encoding="utf-8", timeout=40)
    if error is None:
        assert output.returncode==0,(output.stdout,output.stderr)
    else:
        assert output.returncode and error in output.stdout+output.stderr,(output.stdout,output.stderr)
    return output


def main(binary):
    with fixture() as (origin, ledger), fixture() as (foreign, outside):
        nav=lambda url,title:{"type":"navigate","url":origin+url,"expected_title":title}
        read=lambda expected:{"type":"read","id":"dom_id:status","expected":expected}
        open_tab=lambda tab, source, url, title:{"type":"open_tab","tab":tab,
            "from":origin+source,"url":origin+url,"expected_title":title}
        switch=lambda tab, source, url:{"type":"switch_tab","tab":tab,
            "from":origin+source,"expected_url":origin+url}

        run(binary, origin, [[nav("/login","Sign in"),open_tab("work","/login","/private","Workspace"),
            read("Member"),switch("main","/private","/login"),read("Signed"),
            switch("work","/login","/private"),read("Member"),
            {"type":"close_tab","tab":"work","from":origin+"/private","return_tab":"main","return_url":origin+"/login"},
            read("Signed")],[nav("/private","Workspace"),read("Guest")]])
        assert [member for path,member in ledger if path=="/private"]==[True,False],ledger
        print(json.dumps({"case":"tab lifecycle and isolated authenticated context","verified":True}))

        popup={"type":"open_popup","tab":"dialog","from":origin+"/login","url":origin+"/private",
               "id":"dom_id:details","expected_title":"Workspace"}
        close={"type":"close_tab","tab":"dialog","from":origin+"/private","return_tab":"main",
               "return_url":origin+"/login"}
        before=len(ledger)
        run(binary,origin,[[nav("/login","Sign in"),popup,read("Member"),close,read("Signed")],
                           [nav("/private","Workspace"),read("Guest")]])
        assert [seen for path,seen in ledger[before:] if path=="/private"]==[True,False]
        print(json.dumps({"case":"isolated popup lifecycle and independent cookie outcome","verified":True}))

        before=len(ledger)
        run(binary,origin,[[nav("/login","Sign in"),{**popup,"id":"dom_id:unsafe"}]],
            "popup requires an exact opener-isolated link")
        assert not any(path=="/private" for path,_ in ledger[before:])
        run(binary,origin,[[nav("/login","Sign in"),{**popup,"id":"dom_id:changed"}]],"browser action failed")
        assert not any(path=="/unapproved" for path,_ in ledger[before:])
        print(json.dumps({"case":"popup opener and navigation scope refusal","verified":True}))

        run(binary, origin, [[nav("/unstable","Unstable"),open_tab("signal","/unstable","/signal","Signal"),
             {"type":"api_get","url":origin+"/confirm","expected":{"reloaded":True}},
             switch("main","/signal","/unstable")]], "inactive tab missing or its document changed")
        print(json.dumps({"case":"same-URL document replacement","refused":True}))

        unauthorized=open_tab("outside","/login","/private","Workspace")
        unauthorized["url"]=foreign+"/private"
        run(binary, origin, [[nav("/login","Sign in"),unauthorized]], "origin denied")
        assert not outside,outside
        print(json.dumps({"case":"foreign origin tab","refused":True,"outside_requests":len(outside)}))


if __name__=="__main__":
    main(str(Path(sys.argv[1]).resolve()))
