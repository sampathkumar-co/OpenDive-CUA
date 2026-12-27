"""Run the automatic objective entry through the real Windows Workbench."""
import argparse
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
from pathlib import Path
import sys
from tempfile import TemporaryDirectory
from threading import Thread
from time import perf_counter, sleep
import tkinter as tk
from unittest.mock import patch

from pywinauto import Desktop

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from operator_app import Workbench


CLAUSES = (
    "Check if dispatch.txt exists.",
    "Report Character Map's currently displayed Unicode identifier and character name.",
    "Report Calculator's current mode.",
)
INTENT = " ".join(CLAUSES)
APPS = {"Character Map": "501", "Calculator": "Header"}


class Gateway(BaseHTTPRequestHandler):
    def do_POST(self):
        request = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        query = json.loads(request["messages"][1]["content"])
        if "capabilities" in query:
            self.server.contracts += 1
            stages = [{"kind": "workspace", "requirement": CLAUSES[0]}]
            if not self.server.omit:
                stages.extend({"kind": "installed_application", "requirement": text, "application": app}
                              for text, app in zip(CLAUSES[1:], APPS, strict=True))
            proposal = {"kind": "contract", "stages": stages}
        elif query.get("surface") == "native":
            proposal = {"requirements": [{"kind": "answer", "excerpt": query["intent"]}]}
        elif "read_review" in query:
            wanted = APPS[query["application"]]
            review = query["read_review"]
            matches = [row for row in review["observations"] if row["automation_id"] == wanted]
            proposal = {
                "observation_ids": [row["id"] for row in matches],
                "proofs": [
                    {"requirement_id": requirement, "observation_id": row["id"], "excerpt": row["text"]}
                    for requirement, _ in review["requirements"] for row in matches
                ],
            }
        else:
            wrong = next((row["label"] for row in query["controls"]
                          if row["capability"] == "read" and row["label"] != APPS[query["application"]]), None)
            proposal = ({"kind": "controls", "follow_up": False, "goals": [{"kind": "read", "label": wrong}]}
                        if wrong else {"kind": "abstain"})
        raw = json.dumps({"choices": [{"message": {"content": json.dumps(proposal)}}],
                          "usage": {"prompt_tokens": 0, "completion_tokens": 0, "total_tokens": 0}}).encode()
        self.send_response(200)
        self.send_header("Content-Length", str(len(raw)))
        self.end_headers()
        self.wfile.write(raw)

    def log_message(self, *_):
        pass


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("binary", type=Path)
    cli.add_argument("output", type=Path)
    args = cli.parse_args()
    args.output.mkdir()
    desktop = Desktop(backend="uia")
    server = ThreadingHTTPServer(("127.0.0.1", 0), Gateway)
    server.contracts = 0
    server.omit = True
    Thread(target=server.serve_forever, daemon=True).start()

    def witness(app):
        windows = desktop.windows(title=app)
        if len(windows) != 1:
            return None
        values = [row.window_text() for row in windows[0].descendants()
                  if row.element_info.automation_id == APPS[app] and row.is_visible()]
        return values[0] if len(values) == 1 else None

    try:
        with TemporaryDirectory(prefix="opendive-discovery-") as directory:
            base = Path(directory)
            workspace = base / "workspace"
            workspace.mkdir()
            source = workspace / "dispatch.txt"
            source.write_text("owned development fixture", encoding="utf8")
            results = []
            for name, checkpoint in (("omission", None), ("pause", {"mode":"pause","name":"resume.json"}),
                    ("restarted", {"mode":"resume","name":"resume.json"}),
                    ("consumed", {"mode":"resume","name":"resume.json"})):
                root = tk.Tk()
                root.withdraw()
                app = Workbench(root, args.binary.resolve(strict=True), base / "data")
                app.workspace.set(str(workspace))
                app.task.set(INTENT)
                app.cloud.set(True)
                app.objective_mode.set(True)
                app.auto_discovery.set(True)
                app.diagnostics.set(True)
                app.fields["OPENDIVE_PLANNING_ENDPOINT"].set(f"http://127.0.0.1:{server.server_port}/v1/chat/completions")
                app.fields["OPENDIVE_MODEL"].set("owned-discovery-fixture")
                events, approvals, observed = [], [], {}
                original = app.event

                def record(event):
                    events.append(event)
                    original(event)

                started = perf_counter()
                try:
                    with patch.object(app, "event", side_effect=record):
                        if checkpoint:
                            app.run_task(checkpoint)
                        else:
                            app.run_button.invoke()
                        deadline = perf_counter() + 80
                        while app.process is not None and perf_counter() < deadline:
                            root.update()
                            if app.pending:
                                prompt = app.pending["prompt"]
                                if prompt.startswith("Send the approved instruction and control labels with"):
                                    payload = json.loads(prompt.split("? ", 1)[1])
                                    key = payload["application"]
                                    observed[key] = witness(key)
                                allowed = not prompt.startswith(("Approve exact native action", "Create this exact new text file"))
                                approvals.append({"prompt": prompt, "allowed": allowed})
                                (app.allow if allowed else app.deny).invoke()
                            sleep(.012)
                        assert app.process is None, f"{name} timed out"
                    terminal = [event for event in events if event.get("event") == "objective_result"]
                    (args.output / (name + ".json")).write_text(json.dumps({
                        "terminal": terminal, "events": events, "approvals": approvals,
                        "independent_values": observed, "elapsed_ms": (perf_counter() - started) * 1000,
                        "diagnostics": [app.timeline.item(key,"values")[2] for key in app.timeline.get_children()
                                        if app.timeline.item(key,"values")[1]=="Diagnostics"],
                    }, indent=2), encoding="utf8")
                    assert len(terminal) == 1, terminal
                    result = terminal[0]
                    assert result["verified_effects"] == 0
                    if name == "omission":
                        assert result["status"] == "blocked" and result["observation_count"] == 0
                        assert len(approvals) == 1
                        server.omit = False
                    elif name == "pause":
                        assert result["reason"] == "checkpoint_saved" and not observed
                        assert result["read_results"][0]["result"] == {"exists": True}
                    elif name == "restarted":
                        assert result["objective_verified"] and set(observed) == set(APPS), result
                        assert all(value for value in observed.values()), observed
                        received = {e["label"]:e["text"] for e in result["read_results"] if "label" in e}
                        assert received["501"] == observed["Character Map"], (received, observed)
                        assert received["Header"].casefold().startswith(observed["Calculator"].casefold()), (received,observed)
                    else:
                        assert not result["objective_verified"] and result["observation_count"] == 0
                        assert not observed
                    results.append({"case":name,"status":result["status"]})
                finally:
                    # Character Map is owned by the supervised worker. Close only
                    # the Calculator activated by this disposable run.
                    if "Calculator" in observed:
                        windows = desktop.windows(title="Calculator")
                        ready = next((e for e in events if e.get("event")=="native_objective_application_ready" and
                                      e.get("name")=="Calculator"), None)
                        if ready and len(windows) == 1 and windows[0].process_id() == ready["application_pid"]:
                            windows[0].close()
                    app.close()
            assert server.contracts == 2 and source.read_text(encoding="utf8") == "owned development fixture"
            print(json.dumps({"cases":results,"controlled_contract_requests":server.contracts,"paid_model_calls":0}))
    finally:
        server.shutdown()
        server.server_close()


if __name__ == "__main__":
    main()
