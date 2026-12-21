"""Exercise real Workbench effects with controlled loopback provider replies."""
import argparse
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
from pathlib import Path
import subprocess
import sys
from threading import Thread


class Gateway(BaseHTTPRequestHandler):
    def do_POST(self):
        request=json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        reply=self.server.replies[len(self.server.observed)]
        self.server.observed.append(reply)
        if isinstance(reply,int):
            self.send_response(reply)
            self.send_header("Retry-After","0")
            self.send_header("Content-Length","0")
            self.end_headers()
            return
        query=json.loads(request["messages"][1]["content"])
        if reply=="select":
            positions=[
                [next(item["position"] for item in page["passages"]
                      if "seconds since" in item["text"].casefold())] for page in query["pages"]
            ]
            payload={"kind":"research","per_page":positions}
        else:
            payload={"decision":reply,"evidence":[[1,1]] if reply=="supported" else []}
        data=json.dumps({"choices":[{"message":{"content":json.dumps(payload)}}],
            "usage":{"prompt_tokens":0,"completion_tokens":0,"total_tokens":0}}).encode()
        self.send_response(200)
        self.send_header("Content-Length",str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def log_message(self,*args):
        pass


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary",type=Path)
    parser.add_argument("output",type=Path)
    args=parser.parse_args()
    args.output.mkdir(exist_ok=False)
    server=ThreadingHTTPServer(("127.0.0.1",0),Gateway)
    Thread(target=server.serve_forever,daemon=True).start()
    try:
        cases=[("overload",[503,"select","supported"]),("revise",["select","insufficient","select","supported"]),
               ("quota",[429])]
        records=[]
        for name,sequence in cases:
            server.replies=sequence
            server.observed=[]
            fixture=args.output/(name+"-case.json")
            expected={"urls":["https://www.rfc-editor.org/rfc/rfc868.html"],
                "instruction":"Quote only the definition of the time value in this source. Export the original quotation and source URL to a new workspace file named registration-notes.txt.",
                "expected":"seconds since","minimum_occurrences":1}
            if name=="quota":
                expected.update(expect_abstention=True,stop_diagnostics=["planning endpoint returned HTTP 429"])
            fixture.write_text(json.dumps(expected),encoding="utf-8")
            trace=args.output/(name+".json")
            runner=Path(__file__).with_name("milestone_workbench_public.py")
            result=subprocess.run([sys.executable,"-B",str(runner),str(args.binary),str(trace),
                "--case",str(fixture),"--recovery-calls","1",
                "--local-endpoint",f"http://127.0.0.1:{server.server_port}/v1/chat/completions"],timeout=55)
            success=result.returncode==0 and server.observed==sequence
            records.append({"case":name,"verified":success,"loopback_replies":server.observed,
                            "inference":"controlled response fixture","trace":trace.name})
        (args.output/"summary.json").write_text(json.dumps(records,indent=2),encoding="utf-8")
        return 0 if all(row["verified"] for row in records) else 1
    finally:
        server.shutdown()
        server.server_close()


if __name__=="__main__":
    raise SystemExit(main())
