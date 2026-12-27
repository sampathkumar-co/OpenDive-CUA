"""Exercise live browser-to-file objectives through the Windows Workbench."""
import argparse
from http.server import ThreadingHTTPServer
import json
import os
from pathlib import Path
from tempfile import TemporaryDirectory
from threading import Thread
from time import perf_counter
import tkinter as tk
from unittest.mock import patch

from autonomous_objective_cohort import ENDPOINT, MODEL, Fixture
from operator_app import Workbench
from test_operator_app import wait


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("evidence", type=Path)
    args = parser.parse_args()
    key = os.environ["GEMINI_API_KEY"]
    server = ThreadingHTTPServer(("127.0.0.1", 0), Fixture)
    server.cases = {}
    Thread(target=server.serve_forever, daemon=True).start()
    origin = f"http://127.0.0.1:{server.server_port}"
    cases = [
        ("shipping", "Destination note", "Dock 15 closes at 17:30", "dock-note.txt", None),
        ("archive", "Booking status", "Confirmed for Friday", "booking.txt", "Preserve this file"),
    ]
    rows = []
    try:
        with TemporaryDirectory(prefix="opendive-export-") as directory:
            base = Path(directory)
            workspace = base / "workspace"
            workspace.mkdir()
            root = tk.Tk()
            root.withdraw()
            app = Workbench(root, args.binary.resolve(strict=True), base / "app-data")
            app.workspace.set(str(workspace))
            app.cloud.set(True)
            app.objective_mode.set(True)
            app.fields["OPENDIVE_PLANNING_ENDPOINT"].set(ENDPOINT)
            app.fields["OPENDIVE_MODEL"].set(MODEL)
            profile = app.validated_profile()
            key_target = app.vault.target("OPENDIVE_PLANNING_API_KEY", profile)
            try:
                for case_id, label, value, filename, existing in cases:
                    server.cases[case_id] = {"fields": [{"kind": "text", "label": label, "id": "source", "value": value}], "observed": []}
                    target = workspace / filename
                    if existing is not None:
                        target.write_text(existing, encoding="utf-8")
                    app.set_task_scope("browser", {"label": "Owned dispatch page", "origin": origin,
                        "url": f"{origin}/work?run={case_id}", "expected_title": "Evaluation workspace",
                        "python": os.sys.executable})
                    instruction = f'Read "{label}" and save its text to a new file named {filename}.'
                    app.task.set(instruction)
                    start = perf_counter()
                    approvals = []
                    events = []
                    underlying = app.event
                    def record(data):
                        events.append(data)
                        underlying(data)
                    with patch.object(app.vault, "read", side_effect=lambda target: key if target == key_target else None), \
                         patch.object(app, "event", side_effect=record):
                        app.run_button.invoke()
                        def review():
                            if app.pending:
                                approvals.append(app.pending["prompt"])
                                app.allow.invoke()
                            return app.process is None
                        wait(root, review)
                    actual = target.read_text(encoding="utf-8") if target.is_file() else None
                    should_finish = existing is None
                    verified = app.final_verified and actual == value if should_finish else (
                        not app.final_verified and actual == existing and
                        any(prompt.startswith("Create this exact new text file") for prompt in approvals))
                    rows.append({"case": case_id, "instruction": instruction, "verified": verified,
                        "final_verified": app.final_verified, "expected_text": existing or value,
                        "observed_text": actual, "model_calls": app.calls, "status": app.status.get(),
                        "approvals": approvals, "approval_count": len(approvals), "elapsed_ms": (perf_counter()-start)*1000,
                        "tokens": app.tokens, "events": events,
                        "review": app.review.get("1.0", "end").strip()})
            finally:
                app.close()
    finally:
        server.shutdown()
        server.server_close()
    args.evidence.write_text(json.dumps(rows, indent=2)+"\n", encoding="utf-8")
    return 0 if all(row["verified"] for row in rows) else 1


if __name__ == "__main__":
    raise SystemExit(main())
