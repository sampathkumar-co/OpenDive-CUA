"""Development coverage for single-use checkpoints against a disposable origin."""
import argparse
import csv
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile

sys.path.insert(0,str(Path(__file__).resolve().parents[1]))
import g3_workflows as fixture


def main():
    parser=argparse.ArgumentParser()
    parser.add_argument("exe",type=Path)
    parser.add_argument("evidence",type=Path)
    parser.add_argument("--coordinated",action="store_true")
    parser.add_argument("--typed-input",action="store_true")
    args=parser.parse_args()
    args.evidence.mkdir(parents=True,exist_ok=False)
    fixture.SELECTORS="dom"
    app=fixture.APPS[0]
    original=fixture.page
    fixture.page=lambda app,token:original(app,token).replace('get("option").addEventListener',
        'get("editor").addEventListener("input",e=>report("filled",e.target.value));get("option").addEventListener',1)
    outside,fixture.outside_url=fixture.launch(True)
    server,origin=fixture.launch()
    try:
        with tempfile.TemporaryDirectory() as td:
            root=Path(td)
            workspace,cache,records=root/"w",root/"cache",root/"checkpoints"
            for directory in (workspace,cache,records):
                directory.mkdir()
            note=workspace/"ready.txt"
            note.write_text("initial snapshot",encoding="utf-8")
            if os.name=="nt":
                sid=next(csv.reader(subprocess.check_output(["whoami.exe","/user","/fo","csv","/nh"],text=True).splitlines()))[1].strip()
                assert re.fullmatch(r"S-1-(?:\d+-)*\d+",sid)
                subprocess.run(["icacls.exe",str(root),"/grant",f"*{sid}:RX"],check=True,capture_output=True)
                subprocess.run(["icacls.exe",str(workspace),"/grant",f"*{sid}:(OI)(CI)RX","/T"],check=True,capture_output=True)
            token="checkpoint-test"
            fixture.records[token]={"app":app,"events":[],"navigations":0,"state_reads":0}
            url=f"{origin}/app/{app[0]}?token={token}"
            agreement={"intent":"Update the owned form after checking the ready file",
                "filesystem":{"label":"Owned workspace"},
                "browser":{"label":"Owned form","origin":origin,"url":url,"expected_title":app[1],"python":sys.executable},
                "graph":[
                    {"id":"ready","step":{"kind":"stage","stage":{"kind":"intent","route":"filesystem","intent":"Check if ready.txt exists"}}},
                    {"id":"navigate","depends_on":["ready"],"step":{"kind":"browser","action":{"type":"navigate","url":url,"expected_title":app[1]}}},
                    {"id":"fill","depends_on":["navigate"],"step":{"kind":"browser","action":{"type":"fill","id":"dom_id:editor","value":"resume exactly once"}}}]}
            if args.typed_input:
                agreement["intent"]="Copy the current contents of ready.txt into the owned form"
                agreement["graph"][0]["step"]={"kind":"workspace_read","path":"ready.txt"}
                agreement["graph"][2].update(depends_on=["navigate","ready"],
                    step={"kind":"browser_fill_from_read","read":"ready","selector":"dom_id:editor"})
            request=root/"workflow.json"
            raw=json.dumps(agreement)
            request.write_text(raw,encoding="utf-8")
            def invoke(name,extra,error=None,answers="y\n"*30):
                mode="--operator-workflow" if args.coordinated else "--workflow"
                proc=subprocess.run([str(args.exe.resolve()),"adaptive",mode,str(workspace),str(cache),str(request),*extra],
                    input=answers,env={**os.environ,"OPENDIVE_SUPERVISED_STDIN":"1"},capture_output=True,text=True,encoding="utf-8",errors="replace",timeout=60)
                (args.evidence/(name+".json")).write_text(json.dumps({
                    "exit":proc.returncode,"stdout":proc.stdout,"stderr":proc.stderr,
                    "observed_mutations":fixture.records[token]["events"]},indent=2),encoding="utf-8")
                assert (proc.returncode==0 if error is None else proc.returncode!=0 and error in proc.stderr),(proc.stdout,proc.stderr)
                if args.coordinated:
                    events=[json.loads(line) for line in proc.stdout.splitlines() if line.startswith("{")]
                    receipts=[event for event in events if event.get("event")=="objective_result"]
                    assert len(receipts)==1 and receipts[0]["objective_verified"] is False,receipts
                    if name in {"pause","stale_checkpoint"}:
                        assert receipts[0]["reason"]=="checkpoint_saved" and receipts[0]["verified_effects"]==0
                    if name=="resume":
                        assert receipts[0]["status"]=="partially_satisfied" and receipts[0]["verified_effects"]==1
                    if name=="consumed_checkpoint":
                        assert receipts[0]["verified_effects"]==0
                return proc.stdout

            first=str(records/"first")
            stale=str(records/"stale")
            invoke("unsafe_prefix",["--pause-before","fill",first],"checkpoint prefix must use unconditional")
            paused=invoke("pause",["--pause-before","navigate",first])
            assert '"workflow_graph_paused"' in paused and fixture.records[token]["navigations"]==0
            assert "ready.txt" not in Path(first).read_text(encoding="utf-8")
            checkpoint=Path(first).read_text(encoding="utf-8")
            assert "resume exactly once" not in checkpoint and "initial snapshot" not in checkpoint
            request.write_text(raw+"\n",encoding="utf-8")
            invoke("changed_request",["--resume",first],"checkpoint request or workspace/cache identity changed")
            request.write_text(raw,encoding="utf-8")
            invoke("denied",["--resume",first],"workflow resume denied",answers="y\nn\n")
            assert not Path(first+".claimed").exists()
            invoke("stale_checkpoint",["--pause-before","navigate",stale])
            note.unlink()
            invoke("stale_refused",["--resume",stale],
                "graph stopped" if args.typed_input else "workspace instruction did not resolve")
            assert fixture.records[token]["navigations"]==0 and Path(stale+".claimed").exists()
            note.write_text("fresh snapshot",encoding="utf-8")
            invoke("resume",["--resume",first])
            invoke("consumed_checkpoint",["--resume",first],"workflow checkpoint already consumed")
            expected="fresh snapshot" if args.typed_input else "resume exactly once"
            assert fixture.records[token]["events"]==[["filled",expected]]
            assert fixture.records[token]["navigations"]==1 and not fixture.outside_requests
            result={"cases":8,"passed":8,"observed_mutations":1,"outside_requests":0,"typed_input":args.typed_input,"qualification":False}
            (args.evidence/"summary.json").write_text(json.dumps(result,indent=2),encoding="utf-8")
            print(json.dumps(result))
    finally:
        server.shutdown()
        server.server_close()
        outside.shutdown()
        outside.server_close()


if __name__=="__main__":
    main()
