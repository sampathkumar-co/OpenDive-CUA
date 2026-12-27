"""Train and reuse a native objective through the real Windows Workbench."""
import argparse
import base64
import json
import os
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory
from time import perf_counter
import tkinter as tk
from unittest.mock import patch
from uuid import uuid4

import win32gui
from win32process import GetWindowThreadProcessId

from autonomous_objective_cohort import ENDPOINT, MODEL
from operator_app import Workbench
from test_operator_app import approve_all, wait


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("fixture", type=Path)
    parser.add_argument("evidence", type=Path)
    args = parser.parse_args()
    key = os.environ["GEMINI_API_KEY"]
    rows = []
    title = f"Owned work order intake {uuid4().hex}"
    with TemporaryDirectory(prefix="opendive-native-replay-") as directory:
        base = Path(directory)
        workspace = base / "workspace"
        workspace.mkdir()
        root = tk.Tk()
        root.withdraw()
        app = Workbench(root, args.binary.resolve(strict=True), base / "app-data")
        app.workspace.set(str(workspace))
        app.objective_mode.set(True)
        app.fields["OPENDIVE_PLANNING_ENDPOINT"].set(ENDPOINT)
        app.fields["OPENDIVE_MODEL"].set(MODEL)
        key_target = app.vault.target("OPENDIVE_PLANNING_API_KEY", app.validated_profile())
        try:
            for train in (True, False):
                witness = base / ("training.txt" if train else "replay.txt")
                child = subprocess.Popen([str(args.fixture.resolve(strict=True)), title, str(witness),
                    "Receiving code", "Optional comments", "normal"])
                try:
                    wait(root, lambda: witness.is_file() and win32gui.FindWindow(None, title))
                    handle = win32gui.FindWindow(None, title)
                    assert GetWindowThreadProcessId(handle)[1] == child.pid
                    app.set_task_scope("desktop", {"label": "Owned receiving form", "window":{
                        "pid": child.pid, "class": win32gui.GetClassName(handle), "name": title}})
                    value = "RX-70" if train else "CM-25"
                    instruction = (f'Enter receiving code {value} in the Receiving code field.' if train
                                   else f'fill "Receiving code" with "{value}"')
                    app.task.set(instruction)
                    app.cloud.set(train)
                    app.learn.set(train)
                    events = []
                    underlying = app.event
                    def record(data):
                        events.append(data)
                        underlying(data)
                    start = perf_counter()
                    with patch.object(app.vault, "read", side_effect=lambda target: key if target == key_target else None), \
                         patch.object(app, "event", side_effect=record):
                        app.run_button.invoke()
                        approve_all(app)
                    actual = [base64.b64decode(line).decode("utf-8") for line in witness.read_text(encoding="utf-8-sig").splitlines()[:2]]
                    marker = next((e for e in events if e.get("event") in {"native_objective_verified","adaptive_desktop_completed"}),{})
                    correct_route = marker.get("learned") if train else marker.get("source") == "grounded_local_reuse" and app.calls == 0
                    rows.append({"training": train, "verified": bool(app.final_verified and actual == [value,"initial"] and correct_route),
                        "instruction": instruction, "actual": actual, "model_calls": app.calls, "tokens": app.tokens,
                        "elapsed_ms": (perf_counter()-start)*1000, "events": events,
                        "review": app.review.get("1.0", "end").strip(), "status": app.status.get()})
                finally:
                    child.terminate()
                    child.wait(timeout=5)
                if train and not rows[-1]["verified"]:
                    break
        finally:
            app.close()
    args.evidence.write_text(json.dumps(rows, indent=2)+"\n", encoding="utf-8")
    return 0 if len(rows)==2 and all(row["verified"] for row in rows) else 1


if __name__ == "__main__":
    raise SystemExit(main())
