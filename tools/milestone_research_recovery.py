"""Exercise real Workbench effects with controlled loopback provider replies."""
import argparse
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
from pathlib import Path
import subprocess
import sys
from threading import Thread
from time import monotonic


class Gateway(BaseHTTPRequestHandler):
    def do_POST(self):
        request=json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        if hasattr(self.server,"requests"):
            self.server.requests.append(request)
        reply=self.server.replies[len(self.server.observed)]
        self.server.observed.append(reply)
        self.server.request_times.append(monotonic())
        if isinstance(reply,int):
            self.send_response(reply)
            self.send_header("Retry-After","1" if reply==503 else "0")
            self.send_header("Content-Length","0")
            self.end_headers()
            return
        query=json.loads(request["messages"][1]["content"])
        if reply in {"select","select_title"}:
            def matches(text):
                if reply=="select_title":
                    return "specifications for the network voice protocol" in text.casefold() and not text.endswith(".")
                return "seconds since" in text.casefold()
            positions=[
                [next(item["position"] for item in page["passages"]
                      if matches(item["text"]))] for page in query["pages"]
            ]
            payload={"kind":"research","per_page":positions}
        elif reply=="bad_reference":
            payload={"decision":"supported","evidence":[[1,99]]}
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
               ("bad_reference",["select","bad_reference","supported"]),("quota",[429]),
               ("unsupported",["select","unsupported"]),("title_only",["select_title","supported"])]
        records=[]
        for name,sequence in cases:
            server.replies=sequence
            server.observed=[]
            server.request_times=[]
            fixture=args.output/(name+"-case.json")
            expected={"urls":["https://www.rfc-editor.org/rfc/rfc868.html"],
                "instruction":"Quote only the definition of the time value in this source. Export the original quotation and source URL to a new workspace file named registration-notes.txt.",
                "expected":"seconds since","minimum_occurrences":1}
            if name=="quota":
                expected.update(expect_abstention=True,stop_diagnostics=["planning endpoint returned HTTP 429"])
            elif name=="unsupported":
                expected.update(expect_abstention=True)
            elif name=="title_only":
                expected.update(urls=["https://www.rfc-editor.org/rfc/rfc741.html"],expect_abstention=True,
                    instruction="Quote only an original passage defining the specifications of the Network Voice Protocol. Export the quotation and source URL to a new workspace file named registration-notes.txt.")
            fixture.write_text(json.dumps(expected),encoding="utf-8")
            trace=args.output/(name+".json")
            runner=Path(__file__).with_name("milestone_workbench_public.py")
            result=subprocess.run([sys.executable,"-B",str(runner),str(args.binary),str(trace),
                "--case",str(fixture),"--recovery-calls","0" if name=="title_only" else "1",
                "--local-endpoint",f"http://127.0.0.1:{server.server_port}/v1/chat/completions"],timeout=55)
            retry_delay_ms=None
            if name=="overload" and len(server.request_times)>=2:
                retry_delay_ms=(server.request_times[1]-server.request_times[0])*1000
            success=result.returncode==0 and server.observed==sequence and (
                name!="overload" or retry_delay_ms is not None and retry_delay_ms>=950)
            records.append({"case":name,"verified":success,"loopback_replies":server.observed,
                            "inference":"controlled response fixture","trace":trace.name,
                            "retry_delay_ms":retry_delay_ms})
        (args.output/"summary.json").write_text(json.dumps(records,indent=2),encoding="utf-8")
        return 0 if all(row["verified"] for row in records) else 1
    finally:
        server.shutdown()
        server.server_close()


if __name__=="__main__":
    raise SystemExit(main())
