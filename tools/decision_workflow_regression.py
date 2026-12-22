"""Exercise verified graph values, conditional execution and shared provider limits."""
import argparse
from hashlib import sha256
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
from queue import Queue
import subprocess
from threading import Thread
from urllib.parse import parse_qs, urlsplit
from uuid import uuid4

import workbench_objective_regression as workbench


PAGE = b"""<!doctype html><title>Dispatch approval</title>
<p id="condition">Intake open</p><label for="next">Reference</label><input id="next">
<script>
document.querySelector("#next").addEventListener("input", ({target}) => {
    fetch("/observed?text=" + encodeURIComponent(target.value), {cache: "no-store"});
});
</script>"""
CONTENTS = "request-27"


def run_graph(binary, python, root, case):
    folder = root / case
    workspace, cache = folder / "workspace", folder / "cache"
    workspace.mkdir(parents=True)
    cache.mkdir()
    source = workspace / "reference.txt"
    source.write_text(CONTENTS, encoding="utf-8")
    observed = []
    export = case.startswith("export-")
    destination = workspace / "intake.txt"

    class Fixture(BaseHTTPRequestHandler):
        def log_message(self, *_args):
            pass

        def do_GET(self):
            target = urlsplit(self.path)
            if target.path == "/observed":
                observed.append(parse_qs(target.query)["text"][0])
            self.send_response(200)
            self.send_header("Content-Type", "text/html")
            self.send_header("Content-Length", str(len(PAGE)))
            self.end_headers()
            self.wfile.write(PAGE)

    with ThreadingHTTPServer(("127.0.0.1", 0), Fixture) as fixture:
        server = Thread(target=fixture.serve_forever, daemon=True)
        server.start()
        try:
            origin = f"http://127.0.0.1:{fixture.server_port}"
            request_path = folder / "request.json"
            def node(id, step, dependencies=(), condition=None):
                return {"id": id, "step": step, "depends_on": list(dependencies), "when": condition}
            navigation = node("document", {"kind": "browser", "action": {
                "type": "navigate", "url": origin+"/", "expected_title": "Dispatch approval"}})
            predicate = node("entry", {"kind": "browser", "action": {
                "type": "probe_text", "id": "dom_id:condition", "expected": "Intake open"}}, ["document"])
            read = node("reference", {"kind": "workspace_read", "path": "reference.txt"})
            transfer = node("fill", {"kind": "browser_fill_from_read", "read": "reference",
                "selector": "dom_id:next"}, ["reference", "entry"],
                {"probe": "entry", "equals": case != "false-branch"})
            if case == "undeclared-input":
                transfer["depends_on"].remove("reference")
            intent = "When intake is open, put the reference into the selected form."
            graph = [navigation, predicate, read, transfer]
            if export:
                intent = "Read the intake status and save it to intake.txt"
                browser_read = node("status", {"kind":"browser_read","selector":"dom_id:condition"}, ["document"])
                previous = "status"
                graph = [navigation, browser_read]
                if case == "export-stale":
                    previous = "switch"
                    graph.append(node("switch", {"kind":"browser","action":{"type":"navigate",
                        "url":origin+"/other","expected_title":"Dispatch approval"}}, ["status"]))
                depends = ["status"] if previous == "status" else ["status", previous]
                graph.append(node("save", {"kind":"workspace_create_from_browser","read":"status","path":"intake.txt"}, depends))
            request_path.write_text(json.dumps({
                "intent": intent,
                "filesystem": {"label": "Reference folder"},
                "browser": {"label": "Dispatch approval", "origin": origin, "url": origin+"/",
                            "expected_title": "Dispatch approval", "python": str(python)},
                "graph": graph,
            }), encoding="utf-8")
            env = {k: v for k, v in os.environ.items() if not k.startswith("OPENDIVE_") and not k.endswith("_API_KEY")}
            env.update(OPENDIVE_OPERATOR_PROTOCOL="2", OPENDIVE_OPERATOR_SESSION=uuid4().hex)
            command = [str(binary), "adaptive", "--operator-workflow", str(workspace), str(cache), str(request_path)]
            events, diagnostics, reviews = [], [], []
            with subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                                  text=True, encoding="utf-8", errors="replace", env=env) as child:
                lines = Queue()
                def pump(stream, diagnostic):
                    for line in stream:
                        lines.put((diagnostic, line.strip()))
                    lines.put((diagnostic, None))
                for stream, diagnostic in ((child.stdout, False), (child.stderr, True)):
                    Thread(target=pump, args=(stream, diagnostic), daemon=True).start()
                try:
                    pending = 2
                    while pending:
                        diagnostic, line = lines.get(timeout=40)
                        if line is None:
                            pending -= 1
                        elif line.startswith("OPENDIVE_APPROVAL "):
                            review = json.loads(line.split(" ", 1)[1])
                            prompt = review["prompt"]
                            allow = prompt.startswith((
                                "Approve this dependency graph?", "Open a disposable browser session",
                                "Approve exact browser workflow action?", "Read exact workspace file",
                                "Inspect live controls in the selected browser document?",
                                "Approve exact browser fill in the pinned document?",
                                "Read this exact visible browser selector for the workflow?",
                                "Create this exact new text file in the selected workspace?",
                            ))
                            if case == "export-denied" and prompt.startswith("Create this exact new text file"):
                                allow = False
                            if prompt.startswith("Approve exact browser fill"):
                                if case == "changed-source":
                                    source.write_text("changed locally", encoding="utf-8")
                                if case == "denied-destination":
                                    allow = False
                            frame = {"id": review["id"], "review": review["review"], "allow": allow}
                            reviews.append({"prompt": prompt, "allow": allow})
                            child.stdin.write(json.dumps(frame)+"\n")
                            child.stdin.flush()
                        elif diagnostic:
                            diagnostics.append(line)
                        else:
                            events.append(json.loads(line))
                    rc = child.wait(timeout=5)
                finally:
                    if child.poll() is None:
                        child.kill()
        finally:
            fixture.shutdown()
            server.join(timeout=2)
    evidence = {"case": case, "exit": rc, "events": events, "diagnostics": diagnostics,
                "reviews": reviews, "independent_form_values": observed,
                "independent_workspace": source.read_text(encoding="utf-8"),
                "independent_export": destination.read_text(encoding="utf-8") if destination.exists() else None}
    (folder / "evidence.json").write_text(json.dumps(evidence,indent=2),encoding="utf-8")
    result = next(e for e in events if e.get("event") == "objective_result")
    assert not result["objective_verified"], "a graph without an intent acceptance contract must stay partial"
    assert result["verified_effects"] == (1 if case in {"approved","export-approved"} else 0), evidence
    assert evidence["independent_export"] == ("Intake open" if case == "export-approved" else None), evidence
    assert observed == ([CONTENTS] if case == "approved" else []), evidence
    if case in {"approved", "false-branch", "export-approved"}:
        assert rc == 0 and any(e.get("event") == "workflow_graph_finished" for e in events)
    else:
        assert rc != 0
    if case == "false-branch":
        assert any(e.get("event")=="graph_node_skipped" and e["node"]=="fill" for e in events)
    print(json.dumps({"case": case, "verified_effects": result["verified_effects"], "form": observed}))


def run_planned_workflow(binary, python, root, indexed=False):
    def planner(query):
        if "offers" in query:
            if indexed:
                assert len(query["words"]) == 9, query
                return {"kind":"stages","stages":[
                    {"route":"filesystem","from_word":1,"through_word":4},
                    {"route":"browser","from_word":6,"through_word":9},
                ]}
            return {"kind":"stages","stages":[
                {"route":"filesystem","intent":"Check if samples.txt exists"},
                {"route":"browser","intent":"read the Dispatch status"},
            ]}
        if "words" in query:
            return {"requirements_by_word":[{"kind":"answer","through_word":len(query["words"]),"destination":None}]}
        return {"kind":"form","goals":[{"kind":"read","label":"Dispatch status"}],"follow_up":False}
    page=b'<title>Local shipping form fixture</title><p id="status" aria-label="Dispatch status">Ready for pickup</p>'
    if indexed:
        root=root/"indexed-workflow-profile"
        root.mkdir()
    row=workbench.trial(binary,root,"transfer-reviewed-read","Check if samples.txt exists and read the Dispatch status",
        True,None,"answer",False,python,planner=planner,page=page,
        env_overrides={"OPENDIVE_WORKFLOW_OUTPUT":"json_schema"} if indexed else None)
    assert row["verified"] and row["model_calls"]==3, row
    assert any(r.get("result",{}).get("exists") is True for r in row["read_results"]), row
    assert any(r.get("text")=="Ready for pickup" for r in row["read_results"]), row
    if indexed:
        evidence=json.loads((root/"transfer-reviewed-read"/"evidence.json").read_text(encoding="utf-8"))
        format_=evidence["provider"][0]["request"]["response_format"]
        assert format_["json_schema"]["name"]=="scoped_workflow", format_
    print(json.dumps({"case":"indexed-cross-scope" if indexed else "planned-cross-scope",
                      "verified":True,"model_calls":row["model_calls"]}))


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("binary", type=Path)
    parser.add_argument("evidence", type=Path)
    parser.add_argument("--browser-python", type=Path, required=True)
    args = parser.parse_args()
    binary = args.binary.resolve(strict=True)
    root = args.evidence.resolve()
    root.mkdir(parents=True, exist_ok=False)
    for case in ("approved", "false-branch", "denied-destination", "changed-source", "undeclared-input",
                 "export-approved", "export-denied", "export-stale"):
        run_graph(binary, args.browser_python.resolve(strict=True), root, case)
    run_planned_workflow(binary,args.browser_python.resolve(strict=True),root)
    run_planned_workflow(binary,args.browser_python.resolve(strict=True),root,indexed=True)
    caps = {"max_tokens": 8320, "max_microusd": 8192, "text": {
        "input_tokens": 8192, "output_tokens": 128,
        "input_microusd_per_million": 1000000, "output_microusd_per_million": 0,
    }}
    for label, adjustment in (("token-limit", {"max_microusd": 100000}), ("cost-limit", {"max_tokens": 100000})):
        row = workbench.trial(binary, root, label, workbench.PARAPHRASE, True, workbench.EXISTS, "answer",
                              False, None, env_overrides={"OPENDIVE_OBJECTIVE_INFERENCE_BUDGET": json.dumps(caps|adjustment)})
        assert not row["verified"] and row["model_calls"]==1 and not row["steps"], row
        evidence = json.loads((root/label/"evidence.json").read_text(encoding="utf-8"))
        reservation = next(item["budget"] for item in evidence["events"] if item.get("event") == "objective_inference_budget")
        assert reservation["reserved_tokens"] == 8320 and reservation["reserved_microusd"] == 8192
        print(json.dumps({"case": label, "model_calls": row["model_calls"], "reservation": reservation}))
    (root/"binary-sha256.txt").write_text(sha256(binary.read_bytes()).hexdigest()+"\n", encoding="utf-8")


if __name__ == "__main__":
    main()
