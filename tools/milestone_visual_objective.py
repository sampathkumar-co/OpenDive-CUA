"""Live planner test of the scoped visual fallback on an owned custom-drawn form."""
import argparse
import json
import os
from pathlib import Path
import subprocess
import tempfile
import time
import win32gui
from win32process import GetWindowThreadProcessId
from autonomous_objective_cohort import ENDPOINT, MODEL

# This harness answers approvals itself. Plain piped input is refused by default.
os.environ.setdefault("OPENDIVE_SUPERVISED_STDIN", "1")


def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("binary",type=Path)
    p.add_argument("fixture",type=Path)
    p.add_argument("output",type=Path)
    p.add_argument("--moved",action="store_true")
    p.add_argument("--ambiguous",action="store_true")
    a=p.parse_args()
    cls,title="ODProceduralFixture","UEP procedural test"
    assert not win32gui.FindWindow(cls,title)
    child=subprocess.Popen([str(a.fixture.resolve(strict=True)),"17","hybrid","moved" if a.moved else "initial"])
    try:
        for _ in range(60):
            hwnd=win32gui.FindWindow(cls,title)
            if hwnd and GetWindowThreadProcessId(hwnd)[1]==child.pid:
                try:
                    win32gui.SetForegroundWindow(hwnd)
                except Exception:
                    pass
                if win32gui.GetForegroundWindow()==hwnd:
                    break
            time.sleep(.05)
        else:
            raise RuntimeError("owned visual fixture could not take foreground")
        intent=('Activate Publish in the South lane and verify the screen shows Transfer recorded.' if a.moved
                else 'Activate Inspect in the North lane and verify the screen shows Review recorded.')
        if a.ambiguous:
            intent=("Activate Publish and verify the screen shows Transfer recorded." if a.moved
                    else "Activate Inspect and verify the screen shows Review recorded.")
        request={"mode":"goal","intent":intent,"desktop":{"label":"Owned painted calibration panel",
                    "window":{"pid":child.pid,"name":title,"class":cls}}}
        env={key:value for key,value in os.environ.items()
             if not key.endswith("_API_KEY") and not key.startswith("OPENDIVE_OPERATOR_")}
        env.update(OPENDIVE_PLANNING_ENDPOINT=ENDPOINT,OPENDIVE_MODEL=MODEL,OPENDIVE_OBJECTIVE_CALL_LIMIT="1",
                   OPENDIVE_BLOCK_VISUAL_UPLOAD="1",OPENDIVE_PLANNING_API_KEY=os.environ["GEMINI_API_KEY"])
        with tempfile.TemporaryDirectory(prefix="opendive-visual-objective-") as td:
            base=Path(td)
            workspace,cache=base/"workspace",base/"cache"
            workspace.mkdir()
            cache.mkdir()
            start=time.perf_counter_ns()
            res=subprocess.run([str(a.binary.resolve(strict=True)),"adaptive","--operator-objective",str(workspace),str(cache),"--cloud"],
                               input=json.dumps(request)+"\n"+"y\n"*24,env=env,capture_output=True,
                               encoding="utf-8",errors="replace",timeout=45)
            elapsed=(time.perf_counter_ns()-start)/1e6
        assert GetWindowThreadProcessId(hwnd)[1]==child.pid
        click=win32gui.SendMessage(hwnd,0x8000+90,0,0)
        events=[json.loads(line) for line in res.stdout.splitlines() if line.startswith("{")]
        verified=res.returncode==0 and click==(12 if a.moved else 11) and any(e.get("event")=="native_objective_verified" for e in events)
        actual_stop=(res.returncode!=0 and click==0 and
                     any(e.get("event")=="native_objective_stopped" for e in events) and
                     any(reason in res.stderr for reason in ("planner abstained","no eligible visual review candidate")))
        outcome={"intent":intent,"verified":verified,"correct_ambiguous_stop":a.ambiguous and actual_stop,"actual_click_count_and_row":click,"elapsed_ms":elapsed,
                 "events":events,"diagnostics":res.stderr,"exit":res.returncode}
        a.output.write_text(json.dumps(outcome,indent=2)+"\n",encoding="utf-8")
        print("visual objective",verified,"click_count_and_row",click,"elapsed_ms",round(elapsed,3),flush=True)
        return 0 if (actual_stop if a.ambiguous else verified) else 1
    finally:
        child.terminate()
        child.wait(timeout=5)


if __name__=="__main__":
    raise SystemExit(main())
