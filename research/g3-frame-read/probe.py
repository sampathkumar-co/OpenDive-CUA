"""Exercise scoped nested reads through the normal Rust CLI and owned origins."""
from contextlib import contextmanager
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
from pathlib import Path
import subprocess
import sys
import tempfile
from threading import Thread


@contextmanager
def serve(pages):
    requests=[]
    class Handler(BaseHTTPRequestHandler):
        def do_GET(self):
            requests.append(self.path)
            content=pages.get(self.path)
            if content is None:
                self.send_error(404)
                return
            data=content.encode()
            self.send_response(200)
            self.send_header("Content-Type","text/html; charset=utf-8")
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
            thread.join()


def run(binary,base,root,frames,expected_ok,error=None,expected="Refreshed",approve=True):
    steps=[{"type":"open","url":base+root},
           {"type":"read_frame_text","page_url":base+root,"frames":frames,
            "id":"status","expected":expected}]
    with tempfile.TemporaryDirectory() as temp:
        path=Path(temp)/"plan.json"
        path.write_text(json.dumps({"version":1,"steps":steps}),encoding="utf-8")
        cmd=[binary,"browser","--origin",base,"--python",sys.executable,"--transport","local_http",
             "--plan",str(path),"--execute","--trusted-local-browser"]
        result=subprocess.run(cmd,input="y\n"+("y\n" if approve else "n\n"),
                              capture_output=True,text=True,encoding="utf-8",timeout=30)
    rows=[]
    for line in result.stdout.splitlines():
        try:
            rows.append(json.loads(line))
        except ValueError:
            continue
    if expected_ok:
        assert result.returncode==0,(result.stdout,result.stderr)
        hits=[row["observation"] for row in rows if row.get("step")==2 and row.get("ok")]
        assert len(hits)==1 and hits[0]["frame_depth"]==2 and hits[0]["input_dispatched"] is False,hits
        print(json.dumps({"case":"nested_observation","verified":True,"dispatch_us":hits[0]["dispatch_us"]}))
    else:
        assert result.returncode!=0 and error in result.stdout+result.stderr,(result.stdout,result.stderr)
        assert not any(row.get("step")==2 and row.get("ok") is True for row in rows)
        print(json.dumps({"case":error,"verified_refusal":True}))


if __name__=="__main__":
    outer='<iframe id="outer" src="/outer"></iframe>'
    inner='<iframe id="inner" src="/inner"></iframe>'
    html=lambda fragment:'<!doctype html><meta charset="utf-8">'+fragment
    with serve({"/private":html("other origin oracle")}) as (external,external_requests):
        pages={
            "/":html(outer),
            "/duplicate-frame":html(outer+outer),
            "/cross-origin":html(f'<iframe id="outer" src="{external}/private"></iframe>'),
            "/outer":html(inner),
            "/inner":html("""<div id=status>Initial</div><script>
                const old=document.getElementById('status');
                const node=document.createElement('div');
                node.id='status';node.innerText='Refreshed';old.replaceWith(node);
                </script>"""),
            "/duplicate-target":html('<iframe id="outer" src="/outer-duplicate-target"></iframe>'),
            "/outer-duplicate-target":html('<iframe id="inner" src="/inner-duplicate-target"></iframe>'),
            "/inner-duplicate-target":html('<div id=status>Refreshed</div><div id=status>Refreshed</div>'),
        }
        with serve(pages) as (base,requests):
            binary=str(Path(sys.argv[1]).resolve())
            chain=lambda a,b:[{"id":"outer","url":base+a},{"id":"inner","url":base+b}]
            run(binary,base,"/",chain("/outer","/inner"),True)
            run(binary,base,"/duplicate-frame",chain("/outer","/inner"),False,"iframe missing or ambiguous")
            run(binary,base,"/duplicate-target",chain("/outer-duplicate-target","/inner-duplicate-target"),
                False,"frame read target missing or ambiguous")
            run(binary,base,"/",chain("/outer","/wrong"),False,"frame read scope changed")
            run(binary,base,"/cross-origin",chain("/outer","/inner"),False,"browser action failed")
            run(binary,base,"/",chain("/outer","/inner"),False,"frame text postcondition failed",expected="Old text")
            run(binary,base,"/",chain("/outer","/inner"),False,"browser action declined",approve=False)
            assert not external_requests,external_requests
            print(json.dumps({"outside_origin_requests":len(external_requests),"fixture_requests":len(requests),
                              "qualification":False}))
