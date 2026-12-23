"""Check on Windows that a program is let in once, by the user alone, and that some never stay allowed."""
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time

sys.path.insert(0, str(Path(__file__).resolve().parent))
import live_check
import evaluation_runner as base


class Work(live_check.Live):
    """One run in a given window with its own request fields."""

    def __init__(self, folder, binary, window, extra, allow):
        case = {"id": "access", "class": "live", "place": "desktop", "scopes": ["desktop"], "intent": "What is shown here?", "expect": "verified",
                "witness": {"page": []}, "turns": [{"acts": [], "done": True, "say": "Done"}], "window": {"title": "x", "controls": []}}
        super().__init__(case, folder, binary, Path(sys.executable), 0)
        self.offered, self.extra, self.allow, self.owned = window, extra, allow, None
        self.folder.mkdir(parents=True, exist_ok=True)
        self.window_log = self.folder / "window-events.txt"
        self.window_log.write_text("", encoding="utf-8")

    def request(self, port):
        self.window = self.offered
        return {**super().request(port), **self.extra}

    def decide(self, prompt):
        return self.allow

    def run(self):
        self.drive(40)
        asked = [review["prompt"] for review in self.reviews if review["prompt"].startswith("Start Live here?")]
        return asked, len(self.provider), [event.get("event") for event in self.events], " ".join(self.diagnostics)


def main():
    binary, output = Path(sys.argv[1]).resolve(strict=True), Path(sys.argv[2])
    passed = []

    def check(what, good, seen):
        assert good, f"{what}: {seen}"
        passed.append(what)

    program = subprocess.Popen(["charmap.exe"])
    with tempfile.TemporaryDirectory(prefix="app-access-", ignore_cleanup_errors=True) as scratch:
        folder = Path(scratch)
        try:
            window = find(program.pid)
            offer = {"label": window["name"], "window": window}
            count = iter(range(99))
            run = lambda allow, **extra: Work(folder / str(next(count)), binary, offer, extra, allow)
            first = run(False)
            asked, calls, _, _ = first.run()
            check("a new program is asked for, and No sends nothing", len(asked) == 1 and calls == 0, (asked, calls))
            lasting = first.lasting[0]
            check("the question offers to always allow this program", lasting and lasting["name"].lower() == "charmap" and lasting["id"], lasting)
            asked, calls, events, _ = run(False, allowed=[lasting["id"]]).run()
            check("a program that was always allowed is not asked for", not asked and calls == 1 and "live_app_allowed" in events, (asked, calls, events))
            asked, calls, _, _ = run(False, allowed=[lasting["id"]], strict=True).run()
            check("strict still asks", len(asked) == 1 and calls == 0, (asked, calls))
            asked, calls, _, _ = run(False, allowed=[lasting["id"].replace("charmap", "other")]).run()
            check("another program with a similar path is asked for", len(asked) == 1 and calls == 0, (asked, calls))
            _, calls, _, said = run(True, operator_pid=window["pid"]).run()
            check("OpenDive never uses its own window", calls == 0 and "OpenDive itself" in said, (calls, said[-300:]))
        finally:
            program.kill()
            program.wait(10)
        # The same small window under names that are never allowed for good.
        form = Work(folder / "form", binary, None, {}, False)
        form.case["window"] = {"title": "Access fixture", "controls": [{"kind": "text", "label": "State", "value": "Idle"}]}
        form.open_window()
        form.owned.kill()
        form.owned.wait(10)
        built = next(folder.glob("window-fixture-*.exe"))
        for name, title in (("pwsh", "Access"), ("keepassxc", "Access"), ("regedit", "Access"), ("plain", "My Bank - NetBanking")):
            copy = folder / f"{name}.exe"
            shutil.copy(built, copy)
            owned = subprocess.Popen([str(copy), title, str(folder / "log.txt"), "text", "State", "Idle"])
            try:
                window = find(owned.pid)
                asking = Work(folder / f"{name}-run", binary, {"label": title, "window": window}, {"allowed": [f"file:{copy.resolve()}".lower()]}, False)
                asked, calls, _, _ = asking.run()
                check(f"{name} / {title}: never for good, also when it is in the list", len(asked) == 1 and calls == 0 and asking.lasting == [None], (asked, asking.lasting))
            finally:
                owned.kill()
                owned.wait(10)
    output.write_text(json.dumps({"passed": passed}, indent=1), encoding="utf-8")
    print(json.dumps({"passed": len(passed)}))


def find(pid):
    import ctypes
    from ctypes import wintypes
    user = ctypes.WinDLL("user32")
    for _ in range(200):
        found = []

        @ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)
        def visit(handle, _):
            owner = wintypes.DWORD()
            user.GetWindowThreadProcessId(handle, ctypes.byref(owner))
            if owner.value == pid and user.IsWindowVisible(handle):
                name, kind = ctypes.create_unicode_buffer(256), ctypes.create_unicode_buffer(256)
                user.GetWindowTextW(handle, name, 256)
                user.GetClassNameW(handle, kind, 256)
                if name.value:
                    found.append({"pid": pid, "class": kind.value, "name": name.value})
            return True

        user.EnumWindows(visit, 0)
        if found:
            time.sleep(0.4)
            return found[0]
        time.sleep(0.05)
    raise AssertionError("Character Map did not appear")


if __name__ == "__main__":
    main()
