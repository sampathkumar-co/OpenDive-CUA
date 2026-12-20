"""Compare old typed and new negotiated tab selection in disposable Internet Options windows."""
import argparse
import ctypes
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import time

HERE=Path(__file__).resolve().parents[1]/"research/g2-holdout-v1"
sys.path.insert(0,str(HERE))
from owned import OwnedTree, candidates
from replay_session import Session, eligible


def observe(root,goal):
    result=subprocess.check_output([sys.executable,str(HERE/"recovery_oracle.py"),
        json.dumps([root["handle"],root["pid"],goal])],encoding="utf-8",timeout=20)
    row,=json.loads(result)
    return row


def agrees(action, observation, selected):
    target=action["target"]
    if observation["name"]!=target["name"]:
        return False
    if action["type"]=="desktop_uia_select":
        return (observation["automation_id"]==target["automation_id"]
                and observation["runtime"]==target["runtime"] and observation["selected"] is selected)
    legacy=observation.get("legacy",{})
    return (legacy.get("parent")==target["parent"] and legacy.get("child")==target["child_id"]
            and legacy.get("selected") is selected)


def trial(binary, app, goal, negotiate):
    tree=OwnedTree(os.path.expandvars(app["exe"]),[os.path.expandvars(arg) for arg in app["args"]])
    started=time.perf_counter_ns()
    try:
        previous=[]
        for _ in range(24):
            time.sleep(.25)
            roots=candidates(tree,eligible)
            if len(roots)==1 and roots==previous:
                break
            previous=roots
        else:
            raise RuntimeError("no stable owned root")
        root,=roots
        scope_us=(time.perf_counter_ns()-started)//1000
        with Session(str(binary)) as session:
            proposal=session.act(dict(type="desktop_selection_observe",window=root,
                                      role=0 if negotiate else goal["role"],name=goal["name"]))
            assert proposal["authorization"]=="proposal_only" and proposal["input_dispatched"] is False
            if negotiate:
                assert proposal["role_negotiated"] is True and proposal["resolved_role"]==goal["role"]
            action=proposal["action"]
            assert action["type"] in ("desktop_uia_select","desktop_legacy_select")
            assert action["target"]["root"]==root and action["target"]["name"]==goal["name"]
            assert action["target"]["role"]==goal["role"]
            assert agrees(action,observe(root,goal),False)
            assert tree.owns(root["pid"]) and candidates(tree,eligible)==roots
            result=session.act(action)
            assert result["verified"] and tree.owns(root["pid"])
            assert agrees(action,observe(root,goal),True)
            return dict(goal=goal["id"],negotiated=negotiate,verified=True,route=action["type"],
                        dispatch_us=result["dispatch_us"],scope_us=scope_us,
                        discovery_us=proposal.get("discovery_us"),
                        provider_preparation_us=proposal.get("provider_preparation_us"),
                        revalidate_us=proposal.get("revalidate_us"),
                        verify_us=result.get("verify_us"),elapsed_us=(time.perf_counter_ns()-started)//1000)
    finally:
        assert tree.close()


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("baseline",type=Path)
    parser.add_argument("candidate",type=Path)
    options=parser.parse_args()
    if not __debug__ or os.environ.get("OPENDIVE_PHYSICAL_VALIDATION")!="1" or ctypes.windll.shell32.IsUserAnAdmin():
        raise SystemExit("non-elevated physical development session required")
    app=next(app for app in json.loads((HERE/"manifest.json").read_text(encoding="utf-8"))["apps"]
             if app["id"]=="internet_options")
    failures=0
    for binary,negotiate in [(options.baseline,False),(options.candidate,True)]:
        print(json.dumps(dict(negotiated=negotiate,sha256=hashlib.sha256(binary.read_bytes()).hexdigest())),flush=True)
        for goal in app["goals"]:
            assert goal["op"]=="select" and goal["role"]==50019
            try:
                result=trial(binary,app,goal,negotiate)
            except Exception as error:
                failures+=1
                result=dict(goal=goal["id"],negotiated=negotiate,verified=False,error=str(error)[:280])
            print(json.dumps(result),flush=True)
    return bool(failures)


if __name__=="__main__":
    raise SystemExit(main())

