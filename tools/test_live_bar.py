"""Drive the always-on-top bar through the real Workbench, engine and a real Windows program."""
import json
from pathlib import Path
import subprocess
import sys
import tempfile
from threading import Thread
import time
import tkinter as tk

sys.path.insert(0, str(Path(__file__).resolve().parent))
import evaluation_runner as base
from live_bar import AllowedApps, on_the_way, plain_question
from live_check import LivePlanner
import operator_app
from test_app_access import find


class Memory:
    """Stands in for Credential Manager."""

    def __init__(self):
        self.kept = {}

    target = staticmethod(operator_app.Vault.target)

    def read(self, target):
        return self.kept.get(target)

    def write(self, target, key):
        self.kept[target] = key

    def delete(self, target):
        self.kept.pop(target, None)


def words():
    # The route is shown with the place it is at. It is never obeyed, only cut to size.
    assert on_the_way('press "Tools"', ["View", "Tools", "Ruler"]) == 'press "Tools"\nView › [Tools] › Ruler'
    assert on_the_way('press "Tools"', ["Tools"]) == on_the_way('press "Tools"', {"a": 1}) == on_the_way('press "Tools"', [1, None]) == 'press "Tools"'
    assert len(on_the_way("press", ["x" * 900] * 30)) < 500
    question, why = plain_question('Live wants to put "a {b} c" in "Note". Allow it? Reason for asking: this replaces text you did not mention. {"now":"old","section":"","where":"x"}')
    assert question == 'Put "a {b} c" in "Note"?' and why == "In x. Asking because this replaces text you did not mention. It holds “old” now.", (question, why)
    question, why = plain_question('Start Live here? While it is on. {"planning_destination":{"endpoint":"https://models.example/v1/chat"},"scope":{"application":"charmap","window":"Character Map"}}')
    assert question == "Use charmap?" and "models.example" in why and "Character Map" in why, (question, why)
    assert plain_question("Something else entirely")[0] == "Something else entirely"


def store(folder):
    """Only a signed list counts, whoever wrote the file."""
    vault = Memory()
    apps = AllowedApps(folder, vault)
    assert apps.read() == []
    apps.add({"id": "file:c:\\a.exe", "name": "a"})
    apps.add({"id": "file:c:\\b.exe", "name": "b"})
    assert [app["name"] for app in AllowedApps(folder, vault).read()] == ["a", "b"]
    stored = json.loads(apps.file.read_text())
    stored["apps"].append({"id": "file:c:\\evil.exe", "name": "evil"})
    apps.file.write_text(json.dumps(stored))
    assert apps.read() == [], "an entry typed into the file must not count"
    apps.add({"id": "file:c:\\a.exe", "name": "a"})
    apps.remove("file:c:\\a.exe")
    assert apps.read() == []
    assert AllowedApps(folder, Memory()).read() == []


def main():
    binary, output = Path(sys.argv[1]).resolve(strict=True), Path(sys.argv[2])
    rows = []
    words()
    rows.append("questions are put in plain words")
    program = subprocess.Popen(["charmap.exe"])
    try:
        with tempfile.TemporaryDirectory(prefix="live-bar-", ignore_cleanup_errors=True) as scratch:
            folder = Path(scratch)
            (folder / "store").mkdir()
            store(folder / "store")
            rows.append("only a signed list of apps counts")
            window = find(program.pid)
            case = {"id": "bar", "class": "live", "place": "desktop", "intent": "", "scopes": ["desktop"], "witness": {}}
            run = base.Run(case, folder / "run", binary, sys.executable, {})
            run.planner = LivePlanner([{"acts": [], "done": True}], 0)
            server = run.server()
            Thread(target=server.serve_forever, kwargs={"poll_interval": 0.02}, daemon=True).start()
            root = tk.Tk()
            operator_app.Vault, real = Memory, operator_app.Vault
            app = operator_app.Workbench(root, binary, folder / "data")
            operator_app.Vault = real
            app.fields["OPENDIVE_PLANNING_ENDPOINT"].set(f"http://127.0.0.1:{server.server_port}/v1/chat/completions")
            app.fields["OPENDIVE_MODEL"].set("scripted")
            app.cloud.set(True)
            app.live.set(True)
            app.route_offer = {"desktop": {"label": window["name"], "window": window}}
            bar = app.bar

            def until(what, predicate, seconds=30):
                deadline = time.monotonic() + seconds
                while time.monotonic() < deadline:
                    root.update()
                    if predicate():
                        rows.append(what)
                        return
                    time.sleep(0.01)
                raise AssertionError(f"{what}: bar {bar.state!r} {bar.detail!r}, status {app.status.get()!r}, asked {bar.asked}, "
                                     f"timeline {[app.timeline.item(row, 'values') for row in app.timeline.get_children()]}")

            asks = lambda: bar.asked is not None and str(bar.yes["state"]) == "normal"
            try:
                bar.words.insert(0, "What is shown here?")
                bar.type(None)
                until("the bar shows the question", lambda: bar.asked is not None)
                assert str(bar.yes["state"]) == "disabled", "a click on its way must not answer a question that just appeared"
                until("its buttons work a moment later", asks)
                assert bar.always.winfo_manager() and "charmap" in bar.asks["text"].lower() and not run.provider
                assert bar.window.attributes("-topmost")
                bar.no.invoke()
                until("No ends it and nothing was sent", lambda: app.process is None)
                assert not run.provider and not app.allowed.read()
                app.run_live("What is shown here?")
                until("it asks again after a No", asks)
                bar.always.invoke()
                until("the session is ready", lambda: app.status.get().startswith("Live is on") and bar.state == "Ready")
                assert [entry["name"].lower() for entry in app.allowed.read()] == ["charmap"] and app.allowed_list.size() == 1
                run.planner = LivePlanner([{"acts": [], "done": True, "think_ms": 600}], 0)
                bar.words.insert(0, "What is shown now?")
                bar.type(None)
                until("the bar says that it is thinking", lambda: bar.state == "Thinking")
                until("the words are carried out", lambda: bar.state == "Ready")
                bar.words.insert(0, "Undo that")
                bar.type(None)
                until("an undo is reported with its result", lambda: bar.state == "Ready" and "undo" in bar.detail)
                run.planner = LivePlanner([{"acts": [], "done": True, "think_ms": 1500}], 0)
                app.run_live("What is shown after it?")
                until("the next words still count after an undo", lambda: bar.state == "Thinking")
                bar.stop.invoke()
                until("Stop on the bar ends it", lambda: app.process is None)
                assert bar.state == "Stopped"
                calls = len(run.provider)
                run.planner = LivePlanner([{"acts": [], "done": True}], 0)
                app.run_live("What is shown here?")
                until("an app that is always allowed is not asked for", lambda: app.status.get().startswith("Live is on"))
                assert bar.asked is None and len(run.provider) > calls
                app.allowed_list.selection_set(0)
                app.forget_app()
                until("removing an app ends the session that used it", lambda: app.process is None)
                assert not app.allowed.read()
                app.run_live("What is shown here?")
                until("a removed app is asked for again", asks)
                bar.words.insert(0, "Yes.")
                bar.type(None)
                assert app.pending, "it is not known when these words began"
                bar.words.insert(0, "no no")
                bar.type(None)
                until("a typed No is an answer", lambda: app.process is None)
                app.run_live("What is shown here?")
                until("it asks after a typed No", asks)
                bar.begin(None)
                bar.words.insert(0, "Sure, go ahead")
                bar.type(None)
                until("a typed yes allows it this time", lambda: bar.state == "Ready")
                assert not app.allowed.read()
                for phrase, what in (("no, leave it", "a No without a question ends the work"), ("ok stop", "a typed stop ends it")):
                    if not app.process:
                        app.run_live("What is shown here?")
                        until("a new session asks", asks)
                        bar.yes.invoke()
                        until("the new session is ready", lambda: bar.state == "Ready")
                    run.planner = LivePlanner([{"acts": [], "done": True, "think_ms": 9000}], 0)
                    app.run_live("What is shown once more?")
                    until("it thinks for long", lambda: bar.state == "Thinking")
                    started = time.monotonic()
                    bar.words.insert(0, phrase)
                    bar.type(None)
                    # An engine that cannot end one instruction is stopped as a whole.
                    until(what, lambda: not app.process or phrase != "ok stop" and bar.state == "Ready" and bar.detail.startswith("Stopped"))
                    assert time.monotonic() - started < 7
                if app.process:
                    app.cancel(True)
                    until("the session is over", lambda: app.process is None)
                run.planner = LivePlanner([{"acts": [], "done": True}], 0)
                app.run_live("What is shown here?")
                until("it asks before the shortcut", asks)
                bar.pressed.put("stop")
                until("the stop shortcut ends it while it asks", lambda: app.process is None and bar.asked is None)
                assert set(bar.keys.taken) == {"talk", "stop"} and bar.keys.taken["stop"] in bar.stop["text"], bar.keys.taken
                rows.append("both shortcuts are registered")

                # What was heard answers a question only if it was said after the question was there.
                app.run_live("What is shown here?")
                until("it asks once more", asks)
                app.heard("yes", app.asked_at - 1)
                assert app.pending, "an older yes must not answer"
                app.heard("Always allow this app", time.monotonic())
                root.update()
                assert not app.allowed.read(), "only a click may allow an app for good"
                until("words that are not an answer leave the starting question open", asks)
                spoken = []
                app.voice.announce = spoken.append
                app.heard("అవును", time.monotonic())
                until("a spoken yes allows it this time", lambda: app.status.get().startswith("Live is on"))
                assert not app.allowed.read() and spoken, spoken
                app.heard("cancel", time.monotonic())
                until("a spoken cancel ends the work", lambda: app.process is None)
            finally:
                if app.process:
                    app.cancel(True)
                bar.close()
                server.shutdown()
            root.destroy()
    finally:
        program.kill()
        program.wait(10)
    output.write_text(json.dumps({"passed": rows}, indent=1), encoding="utf-8")
    print(json.dumps({"passed": len(rows)}))


if __name__ == "__main__":
    main()
