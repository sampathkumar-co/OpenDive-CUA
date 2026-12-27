"""Drive a Live session through the real Workbench window, broker and browser."""
import argparse
import json
import os
from pathlib import Path
import sys
import tempfile
from threading import Thread
import time
import tkinter as tk
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parent))
import evaluation_runner as base
from live_check import LivePlanner, bind
from operator_app import Workbench
from operator_voice import Controls


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("binary", type=Path)
    parser.add_argument("evidence", type=Path)
    args = parser.parse_args()
    assert os.name == "nt"
    rows = []
    case = {"id": "workbench", "class": "live", "place": "browser", "intent": "", "scopes": ["browser"], "witness": {}}
    bind(case, [{"kind": "edit", "label": "Note", "value": ""}, {"kind": "checkbox", "label": "Hold", "value": "false"},
                {"kind": "button", "label": "Send order", "value": "Sent"}, {"kind": "text", "label": "State", "value": "Idle"}])
    with tempfile.TemporaryDirectory(prefix="live-workbench-", ignore_cleanup_errors=True) as scratch:
        run = base.Run(case, Path(scratch) / "run", args.binary, sys.executable, {})
        run.planner = LivePlanner([
            {"acts": [["set", "Note", "amber 41"]], "done": True},
            {"acts": [["press", "Send order"]]},
            {"acts": [["on", "Hold"]], "done": True},
        ], 0)
        server = run.server()
        Thread(target=server.serve_forever, kwargs={"poll_interval": 0.02}, daemon=True).start()
        origin = f"http://127.0.0.1:{server.server_port}"
        root = tk.Tk()
        app = Workbench(root, args.binary.resolve(strict=True), Path(scratch) / "data")
        app.fields["OPENDIVE_PLANNING_ENDPOINT"].set(origin + "/v1/chat/completions")
        app.fields["OPENDIVE_MODEL"].set("scripted")
        app.cloud.set(True)
        app.diagnostics.set(True)
        app.live.set(True)
        app.route_offer = {"browser": {"label": "Live fixture", "origin": origin, "url": origin + "/", "expected_title": "Live fixture", "python": sys.executable}}

        def until(what, predicate, seconds=40):
            deadline = time.monotonic() + seconds
            while time.monotonic() < deadline:
                root.update()
                if predicate():
                    rows.append(what)
                    return
                time.sleep(0.01)
            timeline = [app.timeline.item(row, "values") for row in app.timeline.get_children()]
            raise AssertionError(f"{what}: status {app.status.get()!r}, timeline {timeline}, page {run.page_events}")

        try:
            app.run_task()
            until("Live asks before it starts", lambda: app.pending and app.pending["prompt"].startswith("Start Live here?"))
            assert not run.provider and not run.navigations
            app.allow.invoke()
            until("an approved session is ready for words", lambda: app.status.get().startswith("Live is on"))
            app.task.set("Put amber 41 in Note")
            app.run_button.invoke()
            until("typed words are carried out", lambda: ["Note", "amber 41"] in run.page_events and app.status.get().startswith("Live is on"))
            assert app.pending is None
            app.voice.controls = Controls()
            app.voice.controls.direct.set()
            app.voice.publish("spoken", ("press Send order", time.monotonic()))
            until("a spoken request to send still asks", lambda: app.pending and "Send order" in app.pending["prompt"])
            app.voice.publish("spoken", ("no, turn Hold on", time.monotonic()))
            until("a spoken correction withdraws the question", lambda: ["Hold", "true"] in run.page_events)
            assert not any(control == "Send order" for control, _ in run.page_events)
            until("the session waits for more", lambda: app.status.get().startswith("Live is on"))
            started = time.monotonic()
            app.voice.publish("stop", None)
            until("a spoken stop ends the session", lambda: app.process is None)
            stop_ms = round((time.monotonic() - started) * 1000)
            assert app.run_button.cget("text") == "Run task" and not app.live_session
            app.approvals.set("For every step")
            run.planner = LivePlanner([
                {"acts": [["set", "Note", "blue 9"]], "done": True, "say": "I already wrote blue 9"},
                {"acts": [], "done": True, "say": "I wrote blue 9"},
            ], 0)
            app.task.set("Put blue 9 in Note")
            app.run_button.invoke()
            until("strict Live declares exact consent", lambda: app.pending and
                  "Each change or application launch requires your exact approval" in app.pending["prompt"])
            app.allow.invoke()
            until("strict Live asks before its exact edit", lambda: app.pending and
                  "strict confirmation is active" in app.pending["prompt"])
            assert ["Note", "blue 9"] not in run.page_events
            app.deny.invoke()
            until("strict Live returns after the denial", lambda: app.status.get().startswith("Live is on"))
            assert ["Note", "blue 9"] not in run.page_events
            timeline = [app.timeline.item(row, "values") for row in app.timeline.get_children()]
            assert not any("I already wrote blue 9" in str(row) or "I wrote blue 9" in str(row) for row in timeline)
            app.cancel()
            until("strict Live session closes", lambda: app.process is None)
            app.approvals.set("Only when it matters")

            with patch("operator_voice.messagebox.askyesno") as ask, patch.dict(os.environ, {"GEMINI_API_KEY": "synthetic-voice-key-test-01"}):
                app.voice.controls = None
                app.voice.worker_done.clear()
                app.voice.env_key.set(True)
                app.voice.start()
                assert not ask.called and app.voice.controls is None and app.bar.asked == -1
                until("the question about the microphone can be answered", lambda: str(app.bar.no["state"]) == "normal")
                app.bar.no.invoke()
                assert app.voice.controls is None and not app.preferences.get("voice_with_live")
            rows.append("voice needs its own consent before it may start Live tasks")
        finally:
            if app.process:
                app.cancel(True)
            server.shutdown()
        args.evidence.write_text(json.dumps({"passed": rows, "stop_ms": stop_ms, "page_events": run.page_events}, indent=1), encoding="utf-8")
        print(json.dumps({"passed": len(rows), "stop_ms": stop_ms}))
        root.destroy()


if __name__ == "__main__":
    main()
