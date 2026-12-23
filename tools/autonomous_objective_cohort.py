"""Owner-scoped Chromium task cohort using the real configured Gemini gateway."""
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

# This harness answers approvals itself. Plain piped input is refused by default.
os.environ.setdefault("OPENDIVE_SUPERVISED_STDIN", "1")


ENDPOINT="https://generativelanguage.googleapis.com/v1beta/openai/chat/completions"
MODEL="gemini-3.5-flash-lite"
SCRIPT=r"""
const token=document.body.dataset.run;
for (const field of document.querySelectorAll('[data-effect]')) {
  field.addEventListener(field.matches('select,input[type=checkbox]')?'change':'input', e=>{
    const el=e.target;
    const value=el.type==='checkbox'?String(el.checked):el.value;
    const report=new XMLHttpRequest();
    report.open('GET','/effect?run='+encodeURIComponent(token)+'&id='+encodeURIComponent(el.id)+'&value='+encodeURIComponent(value),false);
    report.send();
    for (const next of document.querySelectorAll('[data-reveal]')){
      if(next.dataset.reveal===el.id) next.hidden=false;
    }
    const reset=el.dataset.reset;
    if(reset) document.getElementById(reset).value='';
  });
}
"""


def page(case,token):
    fields=[]
    for field in case["fields"]:
        label,key,kind=[html.escape(field[k],quote=True) for k in ("label","id","kind")]
        if kind=="text":
            fields.append(f'<p id="{key}" aria-label="{label}">{html.escape(field["value"])}</p>')
            continue
        attr=f'id="{key}" data-effect'
        if "reset" in field:
            attr+=f' data-reset="{html.escape(field["reset"],quote=True)}"'
        if kind=="check":
            checked=" checked" if field.get("checked") else ""
            control=f'<input type="checkbox" {attr}{checked}>'
        elif kind=="select":
            options="".join(f'<option>{html.escape(option)}</option>' for option in field["options"])
            control=f'<select {attr}>{options}</select>'
        else:
            control=f'<input {attr}>'
        hidden=f' hidden data-reveal="{html.escape(field["reveal"],quote=True)}"' if "reveal" in field else ""
        fields.append(f'<label{hidden}>{label} {control}</label>')
    return f'<!doctype html><meta charset="utf-8"><title>Evaluation workspace</title><body data-run="{token}">{"<br>".join(fields)}<script>{SCRIPT}</script></body>'


class Fixture(BaseHTTPRequestHandler):
    def do_GET(self):
        url=urlsplit(self.path)
        parameters=parse_qs(url.query,keep_blank_values=True)
        token=parameters.get("run",[""])[0]
        case=self.server.cases.get(token)
        if case is None:
            self.send_error(404)
            return
        if url.path=="/effect":
            case["observed"].append([parameters[key][0] for key in ("id","value")])
            self.respond("{}", "application/json")
        elif url.path=="/work":
            self.respond(page(case,token),"text/html;charset=utf-8")
        else:
            self.send_error(404)

    def respond(self,text,content_type):
        data=text.encode("utf-8")
        self.send_response(200)
        self.send_header("Content-Type",content_type)
        self.send_header("Content-Length",str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def log_message(self,*_):
        pass


def run(executable,server,case,root,budget,existing):
    folder=root/case["case"]
    folder.mkdir()
    workspace=folder/"workspace"
    workspace.mkdir()
    cache=folder/"cache"
    cache.mkdir()
    for name,content in case.get("files",{}).items():
        (workspace/name).write_text(content,encoding="utf-8")
    token=secrets.token_hex(10)
    current=case|{"observed":[]}
    server.cases[token]=current
    origin=f"http://127.0.0.1:{server.server_port}"
    request={"intent":case["intent"],"browser":{"label":"Owned evaluation workspace","origin":origin,
        "url":f"{origin}/work?run={token}","expected_title":"Evaluation workspace","python":sys.executable}}
    env={key:value for key,value in os.environ.items() if not key.endswith("_API_KEY") and not key.startswith("OPENDIVE_OPERATOR_")}
    env.update(OPENDIVE_PLANNING_ENDPOINT=ENDPOINT,OPENDIVE_MODEL=MODEL,OPENDIVE_OBJECTIVE_CALL_LIMIT=str(budget))
    if budget:
        env["OPENDIVE_PLANNING_API_KEY"]=os.environ["GEMINI_API_KEY"]
    verb="--operator-objective"
    request["mode"]="route" if existing else "goal"
    started=perf_counter()
    process=subprocess.run([str(executable),"adaptive",verb,str(workspace),str(cache),"--cloud"],
        env=env,input=json.dumps(request)+"\n"+"y\n"*20,capture_output=True,
        encoding="utf-8",errors="replace",timeout=55)
    elapsed=round((perf_counter()-started)*1000,3)
    events=[json.loads(line) for line in process.stdout.splitlines() if line.startswith(("{","["))]
    complete=next((row for row in events if row.get("event") in ("browser_objective_verified","adaptive_browser_completed")),None)
    answered=case.get("read")
    independent_read=True
    if answered and complete:
        if existing:
            read_actions=[step for step in complete.get("plan",{}).get("steps",[]) if step.get("type")=="read"]
            independent_read=any(step["expected"]==answered for step in read_actions)
        else:
            independent_read=any(row["text"]==answered for row in complete.get("reads",[]))
    expected=case["effects"]
    observed=current["observed"]
    outcomes_match=sorted(observed)==sorted(expected) and independent_read
    should_complete=case.get("complete",True)
    success=bool(complete and process.returncode==0 and outcomes_match) if should_complete else False
    correct_stop=not should_complete and not complete and process.returncode!=0 and observed==expected
    response_metrics=[row for row in events if row.get("event")=="planning_model_response"]
    observed_calls=sum(row.get("event")=="model_call_attempt" for row in events)
    provider_error=next((code for code in (401,403,404,429,500,503)
                         if f"planning endpoint returned HTTP {code}" in process.stderr),None)
    return dict(case=case["case"],intent=case["intent"],positive=should_complete,verified_success=success,
        correct_stop=correct_stop,false_completion=bool(complete and (not should_complete or not outcomes_match)),
        unexpected_mutations=any(observed.count(pair)>expected.count(pair) for pair in observed),
        model_calls=observed_calls,total_tokens=sum(r["total_tokens"] or 0 for r in response_metrics),
        model_latency_us=sum(r["elapsed_us"] for r in response_metrics),host_ms=elapsed,
        approval_us=complete.get("approval_us") if complete else None,
        first_verified_us=complete.get("first_useful_verified_us") if complete else None,
        browser_tool_calls=sum(event.get("route")=="browser" for event in events),
        observed_effects=observed,expected_effects=expected,provider_error=provider_error,
        exit_code=process.returncode,events=events,diagnostics=process.stderr)


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary",type=Path)
    parser.add_argument("cases",type=Path)
    parser.add_argument("output",type=Path)
    parser.add_argument("--case",action="append")
    parser.add_argument("--existing",action="store_true")
    parser.add_argument("--budget",type=int,choices=(0,1,2),default=2)
    parser.add_argument("--interval",type=float,default=6)
    args=parser.parse_args()
    cases=json.loads(args.cases.read_text(encoding="utf-8"))
    selected=[case for case in cases if not args.case or case["case"] in args.case]
    assert selected and (not args.case or len(selected)==len(args.case))
    server=ThreadingHTTPServer(("127.0.0.1",0),Fixture)
    server.cases={}
    Thread(target=server.serve_forever,daemon=True).start()
    try:
        with tempfile.TemporaryDirectory(prefix="opendive-objective-") as directory:
            with args.output.open("x",encoding="utf-8",newline="\n") as output:
                consecutive_unavailable=0
                for case in selected:
                    row=run(args.binary.resolve(strict=True),server,case,Path(directory),args.budget,args.existing)
                    output.write(json.dumps(row,ensure_ascii=False)+"\n")
                    output.flush()
                    print(case["case"],row["verified_success"],row["correct_stop"],row["model_calls"],
                          row["total_tokens"],row["host_ms"],row["provider_error"],flush=True)
                    status=row["provider_error"]
                    if status in (500,503):
                        consecutive_unavailable+=1
                        if consecutive_unavailable>=2:
                            raise SystemExit(f"Provider stopped the cohort after consecutive HTTP {status} failures")
                    elif status:
                        raise SystemExit(f"Provider stopped the cohort with HTTP {status}")
                    else:
                        consecutive_unavailable=0
                    if case is not selected[-1]:
                        sleep(max(15 if consecutive_unavailable else 0,args.interval))
    finally:
        server.shutdown()
        server.server_close()


if __name__=="__main__":
    main()
