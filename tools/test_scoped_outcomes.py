"""Development check for scoped outcomes using an owned checkbox and HTTP oracle."""
import ctypes as C
import hashlib
import http.server
import json
import os
from pathlib import Path
import queue
import subprocess
import sys
import threading
import win32gui as gui
import win32con as wc
from test_routed_batch import window


class Page(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        if self.path == "/":
            data = b'<title>Test</title><input aria-label="Label" type="text">'
            media = "text/html"
        elif self.path == "/result":
            self.server.reads += 1
            data = json.dumps({"preview": bool(gui.SendMessage(self.server.checkbox, wc.BM_GETCHECK))}).encode()
            media = "application/json"
        else:
            self.send_error(404)
            return
        self.send_response(200)
        self.send_header("Content-Type", media)
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def log_message(self, *args):
        pass


def trial(server, hwnd, expected):
    check = server.checkbox
    gui.SendMessage(check, wc.BM_SETCHECK, 0)
    assert not gui.SendMessage(check, wc.BM_GETCHECK)
    server.reads = 0
    origin = f"http://127.0.0.1:{server.server_port}"
    times = [C.c_uint64() for _ in range(4)]
    assert C.windll.kernel32.GetProcessTimes(C.c_void_p(-1), *map(C.byref, times))
    scope = dict(window={"handle": hwnd, "pid": os.getpid(), "name": gui.GetWindowText(hwnd),
                         "class": gui.GetClassName(hwnd)}, process_created=times[0].value,
                 path=[], parent_runtime=[], offset=0, limit=16)
    plan = dict(scope=dict(browser=True, desktop=scope),
                page=dict(url=origin + "/", expected_title="Test"),
                outcomes=[dict(label="Label", desired=dict(kind="text", value="Draft")),
                          dict(label="Enable preview", desired=dict(kind="toggle", value=True))],
                api_checks=[dict(url=origin + "/result", expected={"preview": expected})])
    cmd = [str(binary), "browser", "--execute", "--trusted-local-browser", "--session",
           "--trusted-desktop-batch", "--session-permissions", "--origin", origin, "--python", sys.executable]
    actions = []
    routes = []
    done = None
    with subprocess.Popen(cmd, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                          encoding="utf8") as p:
        try:
            for line in p.stdout:
                e = json.loads(line)
                if e.get("ready"):
                    assert e["scoped_outcomes"]
                    print(json.dumps(plan), file=p.stdin, flush=True)
                if e.get("approval_required"):
                    a = e["action"]
                    k = a["type"]
                    actions.append(k)
                    if k == "navigate":
                        assert a["url"] == plan["page"]["url"]
                    elif k == "inspect_route":
                        assert a["ids"] in (["role:textbox:Label"], ["role:checkbox:Enable preview"])
                    elif k == "fill":
                        assert a["id"] == "role:textbox:Label" and a["value"] == "Draft"
                    elif k == "desktop_uia_search":
                        assert a["request"]["root"] == scope
                    elif k == "desktop_uia_transition":
                        assert a["target"]["root"] == scope["window"] and a["target"]["name"] == "Enable preview"
                    elif k == "api_get":
                        assert a["url"] == plan["api_checks"][0]["url"] and a["expected"] == {"preview": expected}
                    else:
                        assert k == "finish"
                    print("y", file=p.stdin, flush=True)
                if e.get("step_verified"):
                    routes.append(e["route"])
                if e.get("batch_done"):
                    done = e
            rc = p.wait(timeout=5)
            err = p.stderr.read()
        except BaseException:
            p.kill()
            raise
    print(json.dumps(dict(expected=expected, routes=routes, actions=actions, done=done, rc=rc, err=err)), flush=True)
    assert routes[:3] == ["G3", "G3", "G2"]
    assert actions.count("desktop_uia_transition") == actions.count("fill") == server.reads == 1
    assert gui.SendMessage(check, wc.BM_GETCHECK) == 1
    if expected:
        assert rc == 0 and done["api_checks_verified"] == 1 and done["declared_postconditions_verified"]
    else:
        assert rc != 0 and done is None and "no replay" in err and "finish" not in actions


if __name__ == "__main__":
    if not __debug__ or os.environ.get("OPENDIVE_PHYSICAL_VALIDATION") != "1":
        raise SystemExit("explicit physical validation required")
    binary = Path(sys.argv[1]).resolve()
    print(hashlib.sha256(binary.read_bytes()).hexdigest())
    with http.server.ThreadingHTTPServer(("127.0.0.1", 0), Page) as server:
        web = threading.Thread(target=server.serve_forever)
        web.start()
        stop, ready = threading.Event(), queue.Queue()
        ui = threading.Thread(target=window, args=(stop, ready))
        ui.start()
        try:
            hwnd, server.checkbox, _, _ = ready.get(timeout=10)
            for expected in (True, False):
                trial(server, hwnd, expected)
        finally:
            server.shutdown()
            web.join(timeout=5)
            stop.set()
            ui.join(timeout=5)
            assert not ui.is_alive()
