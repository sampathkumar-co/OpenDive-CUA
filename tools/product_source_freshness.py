"""Confirm a changed owned source file prevents an approved browser fill."""
import argparse
from http.server import ThreadingHTTPServer
import json
import os
from pathlib import Path
from queue import Queue
import secrets
import subprocess
import sys
import tempfile
from threading import Thread

from product_ordered_browser import Fixture
from autonomous_objective_cohort import ENDPOINT, MODEL


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary",type=Path)
    parser.add_argument("output",type=Path)
    parser.add_argument("--objective",action="store_true",help="use the authorized free Gemini planner on the owned fixture")
    args=parser.parse_args()
    server=ThreadingHTTPServer(("127.0.0.1",0),Fixture)
    token=secrets.token_hex(10)
    selected={"labels":("Delivery note","Reference"),"mode":"normal","events":[]}
    server.cases={token:selected}
    origin=f"http://127.0.0.1:{server.server_port}"
    Thread(target=server.serve_forever,daemon=True).start()
    try:
        with tempfile.TemporaryDirectory(prefix="opendive-source-freshness-") as temp:
            workspace=Path(temp)/"workspace"
            cache=Path(temp)/"cache"
            workspace.mkdir()
            cache.mkdir()
            source=workspace/"note.txt"
            source.write_text("approved note",encoding="utf-8")
            environment={key:value for key,value in os.environ.items()
                         if not key.endswith("_API_KEY") and not key.startswith("OPENDIVE_OPERATOR_")}
            environment["OPENDIVE_OPERATOR_PROTOCOL"]="1"
            mode="--operator-goal" if args.objective else "--operator-route"
            cmd=[str(args.binary.resolve(strict=True)),"adaptive",mode,str(workspace),str(cache)]
            if args.objective:
                cmd.append("--cloud")
                environment.update(OPENDIVE_PLANNING_ENDPOINT=ENDPOINT,OPENDIVE_MODEL=MODEL,
                                   OPENDIVE_OBJECTIVE_CALL_LIMIT="1",OPENDIVE_PLANNING_API_KEY=os.environ["GEMINI_API_KEY"])
            with subprocess.Popen(cmd,
                    text=True,encoding="utf-8",errors="replace",stdin=subprocess.PIPE,
                    stdout=subprocess.PIPE,stderr=subprocess.PIPE,env=environment) as child:
                stdout=[]
                errors=[]
                approvals=Queue()

                def read_out():
                    stdout.extend(child.stdout)

                def read_err():
                    for line in child.stderr:
                        if line.startswith("OPENDIVE_APPROVAL "):
                            approvals.put(json.loads(line.split(" ",1)[1]))
                        else:
                            errors.append(line.rstrip())
                    approvals.put(None)

                reader=Thread(target=read_out,daemon=True)
                reviewer=Thread(target=read_err,daemon=True)
                reader.start()
                reviewer.start()
                request={"intent":'fill "Delivery note" with the contents of "note.txt"',
                    "browser":{"label":"Owned workspace","origin":origin,
                        "url":f"{origin}/workspace?run={token}","expected_title":"Workflow workspace","python":sys.executable}}

                def send(data):
                    child.stdin.write(json.dumps(data)+"\n")
                    child.stdin.flush()

                changed=False
                try:
                    send(request)
                    for _ in range(8):
                        event=approvals.get(timeout=15)
                        if event is None:
                            break
                        if event["prompt"].startswith("Approve exact browser action") and '"type":"fill"' in event["prompt"]:
                            source.write_text("changed note",encoding="utf-8")
                            changed=True
                        send({"id":event["id"],"allow":True})
                    status=child.wait(timeout=10)
                finally:
                    if child.poll() is None:
                        child.kill()
                        child.wait(timeout=5)
                    reader.join(timeout=3)
                    reviewer.join(timeout=3)
            events=[json.loads(line) for line in stdout if line.startswith("{")]
            result={"changed_at_fill_approval":changed,"returncode":status,"browser_effects":selected["events"],
                    "terminal_events":events,"diagnostics":errors}
            with args.output.open("x",encoding="utf-8") as output:
                json.dump(result,output,indent=2)
            assert changed and status!=0 and not selected["events"],result
            expected_error = "approved source changed before dispatch" if args.objective else "source changed before browser fill"
            assert any(expected_error in error for error in errors),result
            assert not any(row.get("event") in ("adaptive_browser_completed","browser_objective_verified") for row in events),result
            print("Source changed at fill approval; broker refused before writing",flush=True)
    finally:
        server.shutdown()
        server.server_close()


if __name__=="__main__":
    main()
