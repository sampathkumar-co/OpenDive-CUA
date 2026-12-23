"""Start with --live: ready to use, and nothing started, sent, heard or approved.

Without arguments no window opens. --window also opens the real windows on this screen.
Both use a temporary data folder and a stand-in for Credential Manager.
"""
import json
import os
from pathlib import Path
import sys
import tempfile
import tkinter as tk
from types import SimpleNamespace
from unittest.mock import MagicMock, patch

sys.path.insert(0, str(Path(__file__).resolve().parent))
import operator_app
from operator_app import KEYS, OpenOnce, Workbench, live_missing
from test_live_bar import Memory

SAVED = {"OPENDIVE_PLANNING_ENDPOINT": "https://models.example/v1/chat/completions", "OPENDIVE_MODEL": "scripted"}


class Value:
    def __init__(self, value=""):
        self.value = value

    def get(self):
        return self.value

    def set(self, value):
        self.value = value


def workbench(folder, saved, keys=()):
    """The Workbench without its windows."""
    app = Workbench.__new__(Workbench)
    app.data, app.vault = folder, Memory()
    (folder / "providers.json").write_text(json.dumps(saved), encoding="utf-8")
    for name in keys:
        app.vault.write(app.vault.target(KEYS[name], saved), "made-up")
    app.fields = {key: Value(saved.get(key, "")) for key in operator_app.PROFILES.values()}
    app.cloud, app.live, app.status, app.needed, app.key_slot = Value(False), Value(False), Value(), Value(), Value()
    app.key_entry = MagicMock()
    app.key_entry.get.return_value = "made-up"
    app.root, app.tabs, app.bar, app.voice = MagicMock(), MagicMock(), MagicMock(), MagicMock()
    app.root.state.return_value = "withdrawn"
    app.process = app.pending = app.route_offer = None
    app.start, app.send, app.reply = MagicMock(), MagicMock(), MagicMock()
    return app


def quiet(app):
    for used in (app.start, app.send, app.reply, app.voice.start, app.voice.toggle):
        used.assert_not_called()


def needs():
    everything, nothing = lambda _: True, lambda _: False
    assert live_missing(SAVED, everything) == ([], "Planning gateway")
    assert live_missing(SAVED, nothing) == (["Planning gateway key"], "Planning gateway")
    assert live_missing({}, nothing)[0] == ["Planning endpoint", "Planning model", "Planning gateway key"]
    assert live_missing({"OPENDIVE_MODEL": "m"}, lambda name: name == "OpenAI") == ([], "OpenAI")
    assert live_missing({**SAVED, "OPENDIVE_PLANNING_ENDPOINT": "http://127.0.0.1:9/v1"}, nothing)[0] == []


def ready(folder):
    app = workbench(folder, SAVED, ["Planning gateway"])
    app.open_live()
    assert app.live.get() and app.cloud.get() and not app.live_waiting and not app.needed.get()
    app.bar.show.assert_called_once()
    app.root.iconify.assert_called_once()
    app.root.deiconify.assert_not_called()
    quiet(app)


def incomplete(folder):
    app = workbench(folder, {})
    app.open_live()
    assert "Planning endpoint, Planning model, Planning gateway key" in app.needed.get() == app.status.get()
    app.tabs.select.assert_called_with(1)
    app.root.deiconify.assert_called_once()
    app.bar.show.assert_not_called()
    assert not app.live.get() and not app.cloud.get()
    for key, value in SAVED.items():
        app.fields[key].set(value)
    app.save_profile()
    assert app.needed.get() == "Live still needs: Planning gateway key. Enter and save it here."
    app.credential(False)
    assert not app.live_waiting and app.live.get() and app.cloud.get()
    app.bar.show.assert_called_once()
    quiet(app)

    app = workbench(folder, {**SAVED, "OPENDIVE_LIVE_EFFORT": "extreme"}, ["Planning gateway"])
    app.open_live()
    assert app.live_waiting and "Live thinking" in app.needed.get()
    app = workbench(folder, SAVED)
    app.vault = SimpleNamespace(target=Memory.target, read=MagicMock(side_effect=OSError("locked")))
    app.open_live()
    assert app.live_waiting and "locked" in app.needed.get()


def refused(folder):
    """What the hidden main window would say is also said where the user is."""
    app = workbench(folder, SAVED, ["Planning gateway"])
    app.open_live()
    app.route_offer = {"filesystem": {}}
    app.run_live("write a note")
    app.bar.tell.assert_called_with("Not started", app.status.get())
    app.root.deiconify.assert_called_once()
    plain = workbench(folder, SAVED)
    plain.run_live("write a note")
    assert plain.status.get() == "Live needs a model. Turn on Model fallback."
    plain.bar.tell.assert_not_called()
    plain.root.deiconify.assert_not_called()


def again(folder):
    first, second, other = OpenOnce(folder), OpenOnce(folder), OpenOnce(folder / "other")
    try:
        assert first.first and other.first and not second.first and not first.asked()
        second.ask_first()
        assert first.asked() and not first.asked() and not other.asked()
    finally:
        for one in (first, second, other):
            one.close()
    reopened = OpenOnce(folder)
    assert reopened.first
    reopened.close()
    app = workbench(folder, SAVED, ["Planning gateway"])
    app.opened_again()
    app.root.deiconify.assert_called_once()
    app.process = object()
    app.opened_again()
    app.root.deiconify.assert_called_once()
    assert app.bar.show.call_count == 2
    quiet(app)


def command(folder):
    """main() with and without the flag, and when a copy is already open."""
    def run(*flags):
        with (patch.object(sys, "argv", ["operator_app.py", sys.executable, *flags]), patch.dict(os.environ, LOCALAPPDATA=str(folder)),
              patch.object(operator_app.tk, "Tk") as window, patch.object(operator_app, "Workbench") as made):
            operator_app.main()
        return window, made.return_value
    window, app = run()
    window.return_value.withdraw.assert_not_called()
    app.open_live.assert_not_called()
    window, app = run("--live")
    window.return_value.withdraw.assert_called_once()
    app.open_live.assert_called_once()
    window, _ = run("--live")
    window.assert_not_called()
    assert app.once.asked()
    app.once.close()


def pictures(folder):
    """A Google planning key also covers pictures. No other key is ever passed on for them."""
    google, other = "https://generativelanguage.googleapis.com/v1beta/openai/chat/completions", "https://api.example.com/v1/chat/completions"
    for endpoint, own, upload, wanted in ((google, None, True, "planning"), (google, "vision", True, "vision"), (other, None, True, None), (google, None, False, "planning")):
        saved = {"OPENDIVE_PLANNING_API_KEY": "planning", "OPENDIVE_GEMINI_API_KEY": own}
        app = SimpleNamespace(validated_profile=lambda: {"OPENDIVE_PLANNING_ENDPOINT": endpoint}, upload=SimpleNamespace(get=lambda: upload),
                              vault=SimpleNamespace(target=lambda key, profile: key, read=saved.get))
        env = operator_app.Workbench.environment(app, True, SimpleNamespace(name="stop"))
        assert env.get("OPENDIVE_GEMINI_API_KEY") == wanted
        assert ("OPENDIVE_BLOCK_VISUAL_UPLOAD" in env) is not upload
        assert "OPENDIVE_GEMINI_API_KEY" not in operator_app.Workbench.environment(app, False, SimpleNamespace(name="stop"))


def windows(folder):
    """The real windows. The engine is never started, so any program may stand in for it."""
    def opened(name, saved, keys=()):
        data = folder / name
        data.mkdir()
        workbench(data, saved)
        vault = Memory()
        for key in keys:
            vault.write(vault.target(KEYS[key], saved), "made-up")
        root = tk.Tk()
        root.withdraw()
        with patch.object(operator_app, "Vault", lambda: vault):
            app = Workbench(root, Path(sys.executable), data)
        app.open_live()
        root.update()
        return root, app
    root, app = opened("ready", SAVED, ["Planning gateway"])
    try:
        assert root.state() == "iconic" and app.bar.visible() and app.live.get()
        assert app.process is None and app.voice.controls is None
        app.bar.open.invoke()
        root.update()
        assert root.state() == "normal" and app.bar.visible()
    finally:
        app.close()
    root, app = opened("incomplete", {})
    try:
        assert root.state() == "normal" and app.tabs.index("current") == 1 and not app.bar.visible()
        assert "Planning model" in app.needed.get() and app.process is None
    finally:
        app.close()


def main():
    tests = [ready, incomplete, refused, again, command, pictures] + ([windows] if "--window" in sys.argv[1:] else [])
    needs()
    for test in tests:
        with tempfile.TemporaryDirectory(prefix="easy-start-") as folder:
            test(Path(folder))
        print("passed:", test.__name__)


if __name__ == "__main__":
    main()
