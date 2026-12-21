"""Read-only activation probe for a disposable Windows Calculator session."""
import argparse
import json
import os
from pathlib import Path
from queue import Queue
import subprocess
import tempfile
from threading import Thread
from time import perf_counter

from autonomous_objective_cohort import ENDPOINT, MODEL


def calc_pids():
    result=subprocess.check_output(
        ["powershell.exe","-NoProfile","-NonInteractive","-Command",
         "@(Get-Process -Name CalculatorApp,Calculator,calc -ErrorAction SilentlyContinue | Select-Object -ExpandProperty Id) | ConvertTo-Json -Compress"],
        encoding="utf-8",timeout=8).strip()
    if not result:
        return set()
    value=json.loads(result)
    return {value} if isinstance(value,int) else set(value)


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary",type=Path)
    parser.add_argument("output",type=Path)
    a=parser.parse_args()
    assert not calc_pids(),"an existing Calculator session is present"
    env={k:v for k,v in os.environ.items() if not k.endswith("_API_KEY") and not k.startswith("OPENDIVE_OPERATOR_")}
    env.update(OPENDIVE_OPERATOR_PROTOCOL="1",OPENDIVE_PLANNING_ENDPOINT=ENDPOINT,
               OPENDIVE_MODEL=MODEL,OPENDIVE_OBJECTIVE_CALL_LIMIT="1",OPENDIVE_BLOCK_VISUAL_UPLOAD="1",
               OPENDIVE_PLANNING_API_KEY=os.environ["GEMINI_API_KEY"])
    intent="Open Calculator and tell me the value currently displayed. Do not change the calculation."
    with tempfile.TemporaryDirectory(prefix="opendive-calculator-objective-") as td:
        base=Path(td)
        workspace,cache=base/"workspace",base/"cache"
        workspace.mkdir()
        cache.mkdir()
        start=perf_counter()
        proc=subprocess.Popen([str(a.binary.resolve(strict=True)),"adaptive","--operator-goal",str(workspace),str(cache),"--cloud"],
            stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.PIPE,text=True,encoding="utf-8",errors="replace",env=env)
        queue=Queue()
        stdout=[]
        diagnostic=[]
        def watch():
            for line in proc.stderr:
                if line.startswith("OPENDIVE_APPROVAL "):
                    queue.put(json.loads(line.split(" ",1)[1]))
                else:
                    diagnostic.append(line.strip())
            queue.put(None)
        def send(v):
            proc.stdin.write(json.dumps(v)+"\n")
            proc.stdin.flush()
        reader=Thread(target=lambda:stdout.extend(proc.stdout),daemon=True)
        errors=Thread(target=watch,daemon=True)
        reader.start()
        errors.start()
        approvals=[]
        try:
            send({"intent":intent,"launch_app":"Calculator"})
            for _ in range(12):
                prompt=queue.get(timeout=20)
                if prompt is None:
                    break
                label,_,data=prompt["prompt"].partition("? ")
                allow=label.startswith(("Discover installed Windows applications","Inspect the selected Windows application",
                                        "Inspect live controls in this application","Send the approved instruction"))
                if label.startswith("Activate this exact Windows application"):
                    action=json.loads(data.split(". ",1)[1])
                    allow=action["type"]=="desktop_app_activate" and action["app"]["name"]=="Calculator" and not calc_pids()
                if label.startswith("Approve these Windows outcome requirements"):
                    proposed=json.loads(data.split(". ",1)[1])
                    allow=bool(proposed["requirements"]) and all(g["kind"]=="read" for g in proposed["requirements"])
                approvals.append({"stage":label,"allowed":allow})
                send({"id":prompt["id"],"allow":allow})
            code=proc.wait(timeout=8)
        finally:
            if proc.poll() is None:
                proc.kill()
                proc.wait(timeout=5)
            reader.join(timeout=3)
            errors.join(timeout=3)
        events=[json.loads(line) for line in stdout if line.startswith("{")]
        ready=any(event.get("event")=="native_objective_application_ready" for event in events)
        result={"intent":intent,"verified_application_ready":ready,"exit":code,"elapsed_ms":(perf_counter()-start)*1000,
                "new_calculator_pids":sorted(calc_pids()),"approvals":approvals,"events":events,"diagnostics":diagnostic}
        a.output.write_text(json.dumps(result,indent=2)+"\n",encoding="utf-8")
        print("verified activation",ready,"exit",code,flush=True)


if __name__=="__main__":
    main()
