"""Pair actual native tab tasks using a fresh owned settings dialog for each run."""
import argparse
import ctypes
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time

from g2_internet_options_development import HERE, observe
from autonomous_objective_cohort import ENDPOINT, MODEL
from owned import OwnedTree, candidates
from replay_session import eligible

# This harness answers approvals itself. Plain piped input is refused by default.
os.environ.setdefault("OPENDIVE_SUPERVISED_STDIN", "1")


def trial(binary,app,goal,folder,objective,legacy):
    tree=OwnedTree(os.path.expandvars(app["exe"]),[os.path.expandvars(arg) for arg in app["args"]])
    try:
        previous=[]
        for _ in range(24):
            time.sleep(.25)
            roots=candidates(tree,eligible)
            if len(roots)==1 and roots==previous:
                break
            previous=roots
        else:
            raise RuntimeError("no stable owned settings dialog")
        root,=roots
        before=observe(root,goal)
        assert tree.owns(root["pid"]) and before["selected"] is False
        intent=(f'Go to the {goal["name"]} tab in this dialog.' if objective
                else 'select '+json.dumps(goal["name"]))
        request={"mode":"goal" if objective and not legacy else "route","intent":intent,"desktop":{"label":"Owned Internet Options","window":{
            key:root[key] for key in ("pid","name","class")}}}
        started=time.perf_counter_ns()
        command=[str(binary),"adaptive","--operator-objective",
                 str(folder/"workspace"),str(folder/"cache")]
        env={key:value for key,value in os.environ.items()
             if not key.endswith("_API_KEY") and not key.startswith("OPENDIVE_OPERATOR_")}
        if objective:
            command.append("--cloud")
            env.update(OPENDIVE_PLANNING_ENDPOINT=ENDPOINT,OPENDIVE_MODEL=MODEL,OPENDIVE_OBJECTIVE_CALL_LIMIT="2",
                       OPENDIVE_BLOCK_VISUAL_UPLOAD="1",OPENDIVE_PLANNING_API_KEY=os.environ["GEMINI_API_KEY"])
        result=subprocess.run(command,input=json.dumps(request)+"\n"+"y\n"*16,encoding="utf-8",
                              errors="replace",capture_output=True,timeout=50,env=env)
        elapsed_ms=(time.perf_counter_ns()-started)/1e6
        assert tree.owns(root["pid"]) and candidates(tree,eligible)==roots
        after=observe(root,goal)
        events=[json.loads(line) for line in result.stdout.splitlines() if line.startswith("{")]
        verified=any(event.get("event") in ("adaptive_desktop_completed","native_objective_verified") and event.get("verified") for event in events)
        return dict(original_instruction=intent,verified_goal_completed=verified and result.returncode==0 and after["selected"] is True,
                    observed_selected=after["selected"],false_completion=verified and after["selected"] is not True,
                    observed_native_actions=int(after["selected"] is True),model_calls=sum(
                        event.get("event")=="model_call_attempt" for event in events),estimated_provider_cost=0,
                    total_ms=round(elapsed_ms,3),stdout=result.stdout,stderr=result.stderr,returncode=result.returncode)
    finally:
        assert tree.close()


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("baseline",type=Path)
    parser.add_argument("candidate",type=Path)
    parser.add_argument("output",type=Path)
    parser.add_argument("--candidate-only",action="store_true")
    parser.add_argument("--objective",action="store_true")
    options=parser.parse_args()
    if not __debug__ or os.environ.get("OPENDIVE_PHYSICAL_VALIDATION")!="1" or ctypes.windll.shell32.IsUserAnAdmin():
        raise SystemExit("non-elevated physical development session required")
    app=next(row for row in json.loads((HERE/"manifest.json").read_text(encoding="utf-8"))["apps"]
             if row["id"]=="internet_options")
    with tempfile.TemporaryDirectory(prefix="opendive-product-native-") as temporary:
        folder=Path(temporary)
        (folder/"workspace").mkdir()
        (folder/"cache").mkdir()
        with options.output.open("x",encoding="utf-8",newline="\n") as output:
            builds=[("candidate",options.candidate)]
            if not options.candidate_only:
                builds.insert(0,("baseline",options.baseline))
            for goal in app["goals"]:
                for variant,binary in builds:
                    result=trial(binary.resolve(strict=True),app,goal,folder,options.objective,variant=="baseline")
                    result.update(variant=variant,case=goal["id"])
                    output.write(json.dumps(result)+"\n")
                    output.flush()
                    print(goal["id"],variant,result["verified_goal_completed"],result["total_ms"],flush=True)
                    if options.objective:
                        if any(f"HTTP {code}" in result["stderr"] for code in (401,403,429)):
                            raise SystemExit("Provider authorization or allowance stopped the cohort")
                        time.sleep(8)


if __name__=="__main__":
    main()

