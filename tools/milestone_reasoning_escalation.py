"""Matched Workbench tests with controlled primary and alternate endpoints."""
import argparse
import json
from http.server import ThreadingHTTPServer
from pathlib import Path
import subprocess
import sys
from threading import Thread

from milestone_research_recovery import Gateway


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary",type=Path)
    parser.add_argument("output",type=Path)
    args=parser.parse_args()
    args.output.mkdir(exist_ok=False)
    primary=ThreadingHTTPServer(("127.0.0.1",0),Gateway)
    alternate=ThreadingHTTPServer(("127.0.0.1",0),Gateway)
    for server in (primary,alternate):
        Thread(target=server.serve_forever,daemon=True).start()
    try:
        results=[]
        cases=[
            ("ordinary-primary",["select","supported"],False,1,50_000,False,True,0),
            ("ordinary-hybrid",["select","supported"],True,1,50_000,False,True,0),
            ("uncertain-primary",["select","insufficient"],False,1,50_000,False,False,0),
            ("uncertain-hybrid",["select","insufficient"],True,1,50_000,False,True,1),
            ("threshold",["select","insufficient"],True,2,50_000,False,False,0),
            ("cost-cap",["select","insufficient"],True,1,1,False,False,0),
            ("declined",["select","insufficient"],True,1,50_000,True,False,0),
            ("rate-limited",["select",429],True,1,50_000,False,False,0),
        ]
        for name,sequence,enabled,threshold,budget,deny,expected,alt_calls in cases:
            for server,replies in ((primary,sequence),(alternate,["supported"])):
                server.replies=replies
                server.observed=[]
                server.request_times=[]
                server.requests=[]
            config=args.output/(name+"-profile.json")
            config.write_text(json.dumps({"endpoint":f"http://127.0.0.1:{alternate.server_port}/v1/chat/completions",
                "model":"alternate-fixture","failure_threshold":threshold,"max_calls":1,
                "input_tokens":8192,"output_tokens":256,"input_microusd_per_million":2_000_000,
                "output_microusd_per_million":10_000_000,"budget_microusd":budget}),encoding="utf-8")
            case=args.output/(name+"-case.json")
            case.write_text(json.dumps({"urls":["https://www.rfc-editor.org/rfc/rfc868.html"],
                "instruction":"Quote only the definition of the time value. Export the quotation and source URL to the new workspace file registration-notes.txt.",
                "expected":"seconds since","minimum_occurrences":1,"expect_abstention":not expected,
                "stop_diagnostics":["verified source text does not establish","objective approval declined","HTTP 429"]}),
                encoding="utf-8")
            trace=args.output/(name+".json")
            cmd=[sys.executable,"-B",str(Path(__file__).with_name("milestone_workbench_public.py")),
                str(args.binary),str(trace),"--case",str(case),"--phase-timeout","45","--local-endpoint",
                f"http://127.0.0.1:{primary.server_port}/v1/chat/completions"]
            if enabled:
                cmd+=["--escalation-test-config",str(config)]
            if deny:
                cmd.append("--deny-escalation")
            process=subprocess.run(cmd,timeout=75)
            raw=json.loads(trace.read_text(encoding="utf-8")) if trace.is_file() else {}
            scoped=not alternate.requests or (
                alternate.requests[0]["messages"]==primary.requests[-1]["messages"] and
                alternate.requests[0].get("max_completion_tokens")==256)
            passed=process.returncode==0 and primary.observed==sequence and len(alternate.requests)==alt_calls and scoped
            results.append({"case":name,"passed":passed,"completion_expected":expected,
                "primary_requests":len(primary.requests),"escalation_requests":len(alternate.requests),
                "same_review_payload_and_bounded_output":scoped,"elapsed_ms":raw.get("elapsed_ms"),
                "output":raw.get("actual"),"provider":"controlled loopback"})
        (args.output/"summary.json").write_text(json.dumps(results,indent=2),encoding="utf-8")
        return 0 if all(row["passed"] for row in results) else 1
    finally:
        for server in (primary,alternate):
            server.shutdown()
            server.server_close()


if __name__=="__main__":
    raise SystemExit(main())
