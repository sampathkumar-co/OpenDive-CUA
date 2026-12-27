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


def displayed_value(pid):
    script = r"""
Add-Type -AssemblyName UIAutomationClient,UIAutomationTypes
$root = [System.Windows.Automation.AutomationElement]::RootElement
$condition = New-Object System.Windows.Automation.PropertyCondition(
    [System.Windows.Automation.AutomationElement]::NameProperty, 'Calculator')
$matches = @($root.FindAll([System.Windows.Automation.TreeScope]::Children, $condition) |
    ForEach-Object { $_.FindAll([System.Windows.Automation.TreeScope]::Descendants,
        [System.Windows.Automation.Condition]::TrueCondition) } | Where-Object {
    $_.Current.ProcessId -eq PID_PLACEHOLDER -and $_.Current.AutomationId -eq 'CalculatorResults'
})
if ($matches.Count -ne 1) { exit 2 }
$matches[0].Current.Name
"""
    return subprocess.check_output(
        ["powershell.exe","-NoProfile","-NonInteractive","-Command",
         script.replace("PID_PLACEHOLDER", str(int(pid)))],
        encoding="utf-8", timeout=10).strip()


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary",type=Path)
    parser.add_argument("output",type=Path)
    parser.add_argument("--existing-pid",type=int,action="append",default=[],
                        help="previously verified disposable Calculator process")
    parser.add_argument("--export",action="store_true",help="verify a new workspace text export")
    parser.add_argument("--discover",action="store_true",help="let the objective infer the application")
    a=parser.parse_args()
    permitted = set(a.existing_pid)
    assert calc_pids() == permitted,"unexpected Calculator sessions are present"
    before = {pid:displayed_value(pid) for pid in permitted}
    env={k:v for k,v in os.environ.items() if not k.endswith("_API_KEY") and not k.startswith("OPENDIVE_OPERATOR_")}
    env.update(OPENDIVE_OPERATOR_PROTOCOL="1",OPENDIVE_PLANNING_ENDPOINT=ENDPOINT,
               OPENDIVE_MODEL=MODEL,OPENDIVE_OBJECTIVE_CALL_LIMIT="2" if a.discover else "1",OPENDIVE_BLOCK_VISUAL_UPLOAD="1",
               OPENDIVE_PLANNING_API_KEY=os.environ["GEMINI_API_KEY"])
    filename="display-reading.txt"
    intent=("Open Calculator and save the value currently displayed to a new file display-reading.txt. Do not change the calculation."
            if a.export else "Open Calculator and tell me the value currently displayed. Do not change the calculation.")
    if a.discover:
        intent=intent.replace("Open Calculator","Open the Windows arithmetic calculator")
    with tempfile.TemporaryDirectory(prefix="opendive-calculator-objective-") as td:
        base=Path(td)
        workspace,cache=base/"workspace",base/"cache"
        workspace.mkdir()
        cache.mkdir()
        start=perf_counter()
        proc=subprocess.Popen([str(a.binary.resolve(strict=True)),"adaptive","--operator-objective",str(workspace),str(cache),"--cloud"],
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
            scope={"discover_app":True} if a.discover else {"launch_app":"Calculator"}
            send({"mode":"goal","intent":intent,**scope})
            for _ in range(12):
                prompt=queue.get(timeout=20)
                if prompt is None:
                    break
                label,_,data=prompt["prompt"].partition("? ")
                allow=label.startswith(("Send the original instruction to ","Approve these acceptance requirements for the original objective",
                    "Confirm that these freshly reread values answer every approved Windows requirement","Discover installed Windows applications","Inspect the selected Windows application",
                                        "Inspect live controls in this application","Send the approved instruction",
                                        "Send this instruction to"))
                if label.startswith("Activate this exact Windows application"):
                    action=json.loads(data.split(". ",1)[1])
                    allow=action["type"]=="desktop_app_activate" and action["app"]["name"]=="Calculator" and calc_pids() == permitted
                if label.startswith("Approve these Windows outcome requirements"):
                    proposed=json.loads(data.split(". ",1)[1])
                    allow=bool(proposed["requirements"]) and all(g["kind"]=="read" for g in proposed["requirements"])
                if label.startswith("Create this exact new text file"):
                    output=json.loads(data)["action"]
                    allow=a.export and output["type"]=="create" and output["path"]==filename
                entry={"stage":label,"allowed":allow}
                if label.startswith("Send the approved instruction"):
                    entry["offered_controls"]=json.loads(data)["controls"]
                approvals.append(entry)
                send({"id":prompt["id"],"allow":allow})
            code=proc.wait(timeout=8)
        finally:
            if proc.poll() is None:
                proc.kill()
                proc.wait(timeout=5)
            reader.join(timeout=3)
            errors.join(timeout=3)
        events=[json.loads(line) for line in stdout if line.startswith("{")]
        activation=next((e for e in events if e.get("event")=="native_objective_application_ready"),None)
        ready=activation is not None
        current = calc_pids()
        pid = activation.get("application_pid") if activation else None
        after = displayed_value(pid) if pid in current else None
        reads = [r["text"] for event in events if event.get("event")=="native_objective_verified"
                 for r in event["reads"]]
        verified = code == 0 and ready and bool(after) and reads == [after] and (pid not in before or before[pid] == after)
        saved=(workspace/filename).read_text(encoding="utf-8") if (workspace/filename).is_file() else None
        verified=verified and (saved==after if a.export else saved is None)
        result={"intent":intent,"output_text":saved,"verified_application_ready":ready,"verified_display":verified,
                "accessible_display_before":before,"accessible_display_after":after,"exit":code,"elapsed_ms":(perf_counter()-start)*1000,
                "new_calculator_pids":sorted(current - permitted),"approvals":approvals,"events":events,"diagnostics":diagnostic}
        a.output.write_text(json.dumps(result,indent=2)+"\n",encoding="utf-8")
        print("verified activation",ready,"verified display",verified,"exit",code,flush=True)
        return 0 if verified else 1


if __name__=="__main__":
    raise SystemExit(main())
