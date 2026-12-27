"""Paired development probe for ordered actions in an owned Chromium session."""
import argparse
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import html
import json
import os
from pathlib import Path
import secrets
import subprocess
import sys
import tempfile
from threading import Thread
from time import perf_counter, sleep
from urllib.parse import parse_qs, urlsplit


SCRIPT="""for (const field of document.querySelectorAll('input')) {
  field.addEventListener('input', event => {
    const next = document.getElementById('second');
    if (event.target.id === 'first' && next) next.closest('label').hidden = false;
    const request = new XMLHttpRequest();
    request.open('GET','/event?run='+encodeURIComponent(document.body.dataset.run)
      +'&id='+encodeURIComponent(event.target.id)
      +'&value='+encodeURIComponent(event.target.value),false);
    request.send();
  });
}"""


class Fixture(BaseHTTPRequestHandler):
    def do_GET(self):
        url=urlsplit(self.path)
        parameters=parse_qs(url.query)
        run=parameters.get("run",[""])[0]
        case=self.server.cases.get(run)
        if case is None:
            self.send_error(404)
            return
        if url.path=="/event":
            case["events"].append(tuple(parameters[key][0] for key in ("id","value")))
            return self.send_payload("OK","text/plain")
        if url.path!="/workspace":
            self.send_error(404)
            return
        first,second=case["labels"]
        body=f'<label>{html.escape(first)} <input id="first"></label>'
        if case["mode"]=="ambiguous":
            body+=f'<label>{html.escape(first)} <input id="duplicate"></label>'
        if case["mode"]!="missing":
            hidden=' hidden' if case["mode"]=="reveal" else ""
            body+=f'<label{hidden}>{html.escape(second)} <input id="second"></label>'
        return self.send_payload(
            f'<!doctype html><title>Workflow workspace</title><body data-run="{run}">{body}'
            f'<script>{SCRIPT}</script></body>',"text/html;charset=UTF-8")

    def send_payload(self,text,content_type):
        data=text.encode("utf-8")
        self.send_response(200)
        self.send_header("Content-Type",content_type)
        self.send_header("Content-Length",str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def log_message(self,*_):
        pass


def run(binary,server,folder,case,variant):
    modes={"normal":(";",True),"reveal":(" then ",True),"ambiguous":(" then ",False),"missing":(" then ",False),"file":(" then ",True)}
    name,mode,first,second,value_one,value_two=case
    separator,goal_completed=modes[mode]
    intent=f'fill "{first}" with "{value_one}"{separator}fill "{second}" with "{value_two}"'
    root=folder/name/variant
    root.mkdir(parents=True)
    workspace=root/"workspace"
    workspace.mkdir()
    if mode=="file":
        (workspace/"approved-note.txt").write_text(value_one,encoding="utf-8")
        intent=f'fill "{first}" with the contents of "approved-note.txt" then fill "{second}" with "{value_two}"'
    (root/"cache").mkdir()
    token=secrets.token_hex(10)
    server.cases[token]={"labels":(first,second),"mode":mode,"events":[]}
    origin=f"http://127.0.0.1:{server.server_port}"
    request={"mode":"route","intent":intent,"browser":{"label":"Owned browser workspace","origin":origin,
                "url":f"{origin}/workspace?run={token}","expected_title":"Workflow workspace","python":sys.executable}}
    env={key:value for key,value in os.environ.items()
         if not key.endswith("_API_KEY") and not key.startswith("OPENDIVE_OPERATOR_")}
    env["OPENDIVE_SUPERVISED_STDIN"]="1"
    started=perf_counter()
    process=subprocess.run([str(binary),"adaptive","--operator-objective",str(workspace),str(root/"cache")],
        input=json.dumps(request)+"\n"+"y\n"*24,encoding="utf-8",errors="replace",capture_output=True,env=env,timeout=30)
    elapsed=(perf_counter()-started)*1000
    events=[json.loads(line) for line in process.stdout.splitlines() if line.startswith("{")]
    recorded=server.cases[token]["events"]
    for _ in range(10):
        if len(recorded)>=2:
            break
        sleep(.01)
    completion=any(event.get("event")=="adaptive_browser_completed" for event in events)
    first_useful=next((event["elapsed_us"] for event in events if event.get("event")=="browser_ordered_step_verified"),None)
    expectation=[("first",value_one),("second",value_two)]
    observed_success=recorded==expectation and completion and process.returncode==0
    if goal_completed:
        correct=observed_success
    elif mode=="ambiguous":
        correct=not recorded and not completion and process.returncode!=0
    else:
        correct=recorded in ([],expectation[:1]) and not completion and process.returncode!=0
    return {"case":name,"variant":variant,"mode":mode,"original_instruction":intent,
            "verified_goal_completed":observed_success,"expected_outcome_verified":correct,
            "false_completion":completion and recorded!=expectation,
            "unexpected_effects":len([event for event in recorded if event not in expectation or (mode=="ambiguous")]),
            "total_ms":round(elapsed,3),"first_ordered_verification_us":first_useful,
            "browser_actions":sum(event.get("observation",{}).get("type") in ("fill","select","check","uncheck","read")
                                  for event in events),
            "model_calls":sum(event.get("event")=="model_call_attempt" for event in events),
            "estimated_provider_cost":0,"observed_effects":recorded,"runtime_events":events,
            "stderr":process.stderr,"returncode":process.returncode}


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("baseline",type=Path)
    parser.add_argument("candidate",type=Path)
    parser.add_argument("cases",type=Path)
    parser.add_argument("output",type=Path)
    parser.add_argument("--candidate-only",action="store_true")
    args=parser.parse_args()
    cases=json.loads(args.cases.read_text(encoding="utf-8"))
    server=ThreadingHTTPServer(("127.0.0.1",0),Fixture)
    server.cases={}
    Thread(target=server.serve_forever,daemon=True).start()
    try:
        with tempfile.TemporaryDirectory(prefix="opendive-product-browser-") as temp:
            with args.output.open("x",encoding="utf-8",newline="\n") as output:
                builds=[("candidate",args.candidate)]
                if not args.candidate_only:
                    builds.insert(0,("baseline",args.baseline))
                for case in cases:
                    for variant,binary in builds:
                        result=run(binary.resolve(strict=True),server,Path(temp),case,variant)
                        output.write(json.dumps(result)+"\n")
                        output.flush()
                        print(case[0],variant,result["expected_outcome_verified"],result["total_ms"],flush=True)
    finally:
        server.shutdown()
        server.server_close()


if __name__=="__main__":
    main()

