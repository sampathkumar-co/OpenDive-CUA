"""Exercise complete and incomplete answers against an owned Windows application."""

import argparse
import ctypes
from ctypes import wintypes
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory
from threading import Thread
from time import monotonic, sleep
import uuid

# This harness answers approvals itself. Plain piped input is refused by default.
os.environ.setdefault("OPENDIVE_SUPERVISED_STDIN", "1")


CLAUSES = ("Tell me which shift is on duty,", "and give the handover time.")
VALUES = ("Night shift", "Handover at 21:40")
FIXTURE = """
using System;
using System.IO;
using System.Windows.Forms;
public static class Fixture {
    [STAThread]
    public static void Main(string[] args) {
        var form = new Form { Text = args[0] };
        var first = new Label { Left = 15, Top = 15, AutoSize = true, Text = args[2] };
        var second = new Label { Left = 15, Top = 50, AutoSize = true, Text = args[3] };
        form.Controls.AddRange(new Control[] { first, second });
        form.Shown += (sender, e) => File.WriteAllLines(args[1], new[] { first.Text, second.Text });
        Application.Run(form);
    }
}
"""


class Gateway(BaseHTTPRequestHandler):
    def do_POST(self):
        data = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        query = json.loads(data["messages"][1]["content"])
        if query.get("surface") == "native":
            proposal = {"requirements": [{"kind": "answer", "excerpt": clause} for clause in CLAUSES]}
        elif "read_review" in query:
            observed = {row["text"]: row["id"] for row in query["read_review"]["observations"]}
            values = VALUES[:1] if self.server.incomplete else VALUES
            proposal = {"observation_ids": [observed[value] for value in values],
                        "proofs": [{"requirement_id": number, "observation_id": observed[value],
                                    "excerpt": value} for number, value in enumerate(values, start=1)]}
        else:
            label = next(row["label"] for row in query["controls"] if row["capability"] == "read")
            proposal = {"kind": "controls", "follow_up": False, "goals": [{"kind": "read", "label": label}]}
        body = json.dumps({"choices": [{"message": {"content": json.dumps(proposal)}}]}).encode()
        self.send_response(200)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *_):
        pass


def window_scope(title, pid, witness):
    user = ctypes.WinDLL("user32", use_last_error=True)
    user.FindWindowW.argtypes = [wintypes.LPCWSTR, wintypes.LPCWSTR]
    user.FindWindowW.restype = wintypes.HWND
    user.GetWindowThreadProcessId.argtypes = [wintypes.HWND, ctypes.POINTER(wintypes.DWORD)]
    user.GetClassNameW.argtypes = [wintypes.HWND, wintypes.LPWSTR, ctypes.c_int]
    deadline = monotonic() + 10
    while monotonic() < deadline:
        handle = user.FindWindowW(None, title)
        if handle and witness.exists():
            actual_pid = wintypes.DWORD()
            user.GetWindowThreadProcessId(handle, ctypes.byref(actual_pid))
            window_class = ctypes.create_unicode_buffer(256)
            assert actual_pid.value == pid and user.GetClassNameW(handle, window_class, len(window_class))
            return {"pid": pid, "name": title, "class": window_class.value}
        sleep(0.04)
    raise AssertionError("owned Windows fixture did not appear")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    args.output.mkdir()
    gateway = ThreadingHTTPServer(("127.0.0.1", 0), Gateway)
    Thread(target=gateway.serve_forever, daemon=True).start()
    env = dict(os.environ, OPENDIVE_MODEL="owned-native-fixture",
               OPENDIVE_PLANNING_ENDPOINT=f"http://127.0.0.1:{gateway.server_port}/v1/chat/completions")
    env.pop("OPENDIVE_OBJECTIVE_CALL_LIMIT", None)
    try:
        with TemporaryDirectory() as directory:
            base = Path(directory)
            compiler = Path(os.environ["SystemRoot"]) / "Microsoft.NET/Framework64/v4.0.30319/csc.exe"
            fixture, source, witness = base / "fixture.exe", base / "fixture.cs", base / "visible.txt"
            source.write_text(FIXTURE, encoding="utf-8")
            subprocess.run([str(compiler), "/nologo", "/target:winexe", "/r:System.Windows.Forms.dll",
                            "/r:System.Drawing.dll", f"/out:{fixture}", str(source)], check=True)
            workspace, cache = base / "workspace", base / "cache"
            workspace.mkdir()
            cache.mkdir()
            title = f"Owned dispatch board {uuid.uuid4().hex}"
            with subprocess.Popen([str(fixture), title, str(witness), *VALUES]) as owned:
                try:
                    window = window_scope(title, owned.pid, witness)
                    request = {"mode": "goal", "intent": " ".join(CLAUSES),
                               "desktop": {"label": title, "window": window}}
                    for incomplete in (False, True):
                        gateway.incomplete = incomplete
                        response = subprocess.run([
                            str(args.binary.resolve(strict=True)), "adaptive", "--operator-objective",
                            str(workspace), str(cache), "--cloud",
                        ], input=json.dumps(request) + "\n" + "y\n" * 32, env=env,
                            capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=40)
                        observed = witness.read_text(encoding="utf-8-sig").splitlines()
                        events = [json.loads(line) for line in response.stdout.splitlines() if line.startswith("{")]
                        receipts = [event for event in events if event.get("event") == "objective_result"]
                        case = "incomplete" if incomplete else "complete"
                        (args.output / f"{case}.json").write_text(json.dumps({
                            "events": events, "diagnostics": response.stderr, "independent_values": observed,
                            "exit": response.returncode,
                        }, indent=2), encoding="utf-8")
                        assert len(receipts) == 1 and observed == list(VALUES), (response.stderr, receipts)
                        receipt = receipts[0]
                        assert receipt["objective_verified"] is not incomplete and receipt["verified_effects"] == 0, receipt
                        if not incomplete:
                            assert [entry["text"] for entry in receipt["read_results"]] == observed, receipt
                        assert not list(workspace.iterdir())
                finally:
                    owned.terminate()
        print("2/2 owned Windows application cases, including incomplete semantic evidence refusal")
    finally:
        gateway.shutdown()
        gateway.server_close()


if __name__ == "__main__":
    main()
