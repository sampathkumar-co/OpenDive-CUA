"""Owned loopback graph verification, including authenticated browser context."""
import argparse
import json
from pathlib import Path
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "research" / "g3-frame-read"))
from tab_probe import fixture


def node(name, action, after=(), when=None):
    return {"id": name, "depends_on": list(after), "when": when,
            "step": {"kind": "browser", "action": action}}


def main():
    parser=argparse.ArgumentParser()
    parser.add_argument("exe", type=Path)
    parser.add_argument("evidence", type=Path)
    parser.add_argument("--coordinated",action="store_true")
    args=parser.parse_args()
    args.evidence.mkdir(parents=True,exist_ok=False)
    with fixture() as (origin,ledger), fixture() as (other,outside), tempfile.TemporaryDirectory() as temp:
        root=Path(temp)
        workspace,cache=root/"workspace",root/"cache"
        workspace.mkdir()
        cache.mkdir()
        def call(name,graph,expected_error=None):
            path=root/"graph.json"
            path.write_text(json.dumps({"intent":"Inspect owned browser session", "browser":{
                "label":"Owned test origin","origin":origin,"url":origin+"/login","expected_title":"Sign in","python":sys.executable},
                "graph":graph}),encoding="utf-8")
            mode="--operator-workflow" if args.coordinated else "--workflow"
            result=subprocess.run([str(args.exe.resolve()),"adaptive",mode,str(workspace),str(cache),str(path)],
                                  input="y\n"*28,capture_output=True,text=True,encoding="utf-8",errors="replace",timeout=60)
            (args.evidence/f"{name}.json").write_text(json.dumps({
                "exit":result.returncode,"stdout":result.stdout,"stderr":result.stderr},indent=2),encoding="utf-8")
            assert (result.returncode==0 if expected_error is None else
                    result.returncode!=0 and expected_error in result.stderr), (result.stdout,result.stderr)
            trace=[json.loads(line) for line in result.stdout.splitlines() if line.startswith("{")]
            if args.coordinated:
                terminal=[item for item in trace if item.get("event")=="objective_result"]
                assert len(terminal)==1 and terminal[-1] is trace[-1],trace
                assert terminal[0]["objective_verified"] is False and terminal[0]["outstanding_requirements"]>=1,terminal
                assert terminal[0]["status"]==("partially_satisfied" if expected_error is None else "blocked"),terminal
            return trace

        nav=lambda suffix,title:{"type":"navigate","url":origin+suffix,"expected_title":title}
        read=lambda expected:{"type":"read","id":"dom_id:status","expected":expected}
        open_tab={"type":"open_tab","tab":"details","from":origin+"/login","url":origin+"/private","expected_title":"Workspace"}
        probe={"type":"probe_text","id":"dom_id:status","expected":"Member"}
        graph=[
            node("member",read("Member"),("probe",),{"probe":"probe","equals":True}),
            node("login",nav("/login","Sign in")),
            node("anonymous",read("Guest"),("probe",),{"probe":"probe","equals":False}),
            node("tab",open_tab,("login",)),
            node("probe",probe,("tab",)),
        ]
        trace=call("authenticated",graph)
        assert [item["node"] for item in trace if item.get("event")=="graph_node_verified"]==["login","tab","probe","member"]
        assert [item["node"] for item in trace if item.get("event")=="graph_node_skipped"]==["anonymous"]
        browser=[item for item in trace if item.get("route")=="browser"]
        assert len({item["worker_pid"] for item in browser})==1 and browser[-1]["context_closed"] is True
        graph_result=next(item for item in trace if item.get("event")=="workflow_graph_finished")
        assert graph_result["verified_nodes"]==4 and not graph_result["task_completed"]
        call("new_context",[node("anonymous",nav("/private","Workspace")),node("guest",read("Guest"),("anonymous",))])
        assert [member for path,member in ledger if path=="/private"]==[True,False],ledger
        before=list(ledger)
        call("cycle",[node("a",read("Member"),("b",)),node("b",read("Member"),("a",))],"workflow graph cycle")
        call("foreign",[node("login",nav("/login","Sign in")),node("tab",{**open_tab,"url":other+"/private"},("login",))],"origin denied")
        call("invalid_condition",[node("login",nav("/login","Sign in")),
                                  node("read",read("Member"),("login",),{"probe":"login","equals":True})],
             "condition requires an unconditional browser probe")
        assert ledger==before and not outside,(ledger,outside)
        summary={"cases":5,"passed":5,"outside_requests":0,"session_isolation":True,"qualification":False}
        (args.evidence/"summary.json").write_text(json.dumps(summary,indent=2),encoding="utf-8")
        print(json.dumps(summary))


if __name__=="__main__":
    main()
