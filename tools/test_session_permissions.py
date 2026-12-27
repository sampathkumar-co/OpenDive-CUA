"""Windows opt-in smoke test. Uses only its own window and ephemeral loopback site."""
import ctypes
import http.server
import json
import os
import pathlib
import subprocess
import sys
import threading

def run(args, frames, events):
    if args[0]=="browser" and sys.argv[2:]==["--headed"]:
        args=[*args,"--foreground-browser","--transport","local_http"]
    data = "".join((s if isinstance(s,str) else json.dumps(s))+"\n" for s in frames)
    p = subprocess.run([str(pathlib.Path(sys.argv[1]).resolve()),*args,"--session-permissions"],
                       input=data,text=True,capture_output=True,timeout=60)
    rows = [json.loads(line) for line in p.stdout.splitlines()]
    assert p.returncode == 0, (p.stderr, rows[-2:])
    assert len(rows)==len(events), rows
    for row, key in zip(rows,events):
        assert row.get(key), (key,row)
    print(args[0], events, flush=True)
    return rows

def desktop():
    import win32gui
    import win32con
    import queue
    ready = queue.Queue()
    def window():
        hwnd = win32gui.CreateWindow("Static","Permission test",win32con.WS_OVERLAPPEDWINDOW,
                                     20,20,320,160,0,0,0,None)
        try:
            win32gui.ShowWindow(hwnd,win32con.SW_SHOWNOACTIVATE)
            ready.put(hwnd)
            while win32gui.IsWindow(hwnd):
                win32gui.PumpWaitingMessages()
                if stop.wait(.01):
                    break
        finally:
            if win32gui.IsWindow(hwnd):
                win32gui.DestroyWindow(hwnd)
    stop = threading.Event()
    t = threading.Thread(target=window)
    t.start()
    try:
        hwnd = ready.get(timeout=5)
        values = [ctypes.c_uint64() for _ in range(4)]
        assert ctypes.windll.kernel32.GetProcessTimes(ctypes.c_void_p(-1),*[ctypes.byref(v) for v in values])
        window_id = dict(handle=hwnd,pid=os.getpid(),name=win32gui.GetWindowText(hwnd),
                         **{"class":win32gui.GetClassName(hwnd)})
        page = dict(type="desktop_uia_page",request=dict(window=window_id,process_created=values[0].value,
                    path=[],parent_runtime=[],offset=0,limit=8))
        rows = run(["desktop-session","--execute","--trusted-desktop-session"],
                   [page,"session",page,"revoke",page,"y"],
                   ["ready","session_option","ok","permission_used","ok","permissions_revoked","session_option","ok"])
        assert rows[1]["session_option"] == rows[3]["permission_used"]
    finally:
        stop.set()
        t.join()

def browser():
    class Page(http.server.BaseHTTPRequestHandler):
        def do_GET(self):
            self.send_response(200)
            self.send_header("Content-Type","text/html")
            body=b"<title>Test</title><h1>Local</h1>"
            self.send_header("Content-Length",str(len(body)))
            self.end_headers()
            self.wfile.write(body)
        def log_message(self,*args):
            pass
    with http.server.ThreadingHTTPServer(("127.0.0.1",0),Page) as server:
        thread=threading.Thread(target=server.serve_forever)
        thread.start()
        try:
            origin=f"http://127.0.0.1:{server.server_port}"
            nav=dict(type="navigate",url=origin+"/test",expected_title="Test")
            observe=dict(type="observe")
            rows=run(["browser","--execute","--trusted-local-browser","--session","--python",sys.executable,
                      "--origin",origin],
                     [nav,"session",nav,observe,"session",observe,"revoke",observe,"y",dict(type="finish"),"y"],
                     ["ready","session_option","ok","permission_used","ok","session_option","ok","permission_used",
                      "ok","permissions_revoked","session_option","ok","approval_required","ok","session_closed"])
            assert rows[-1]["actions"] == 6 and rows[-1]["context_closed"]
            assert rows[1]["session_option"] != rows[5]["session_option"]
            assert "session_option" not in rows[-3]
        finally:
            server.shutdown()
            thread.join()

if __name__=="__main__":
    if not __debug__ or sys.platform!="win32" or os.environ.get("OPENDIVE_PHYSICAL_VALIDATION")!="1":
        raise SystemExit("requires Windows physical validation opt-in and assertions")
    if sys.argv[2:] not in ([],["--headed"]):raise SystemExit("unexpected option")
    browser()
    if sys.argv[2:]:print("Headed local browser permissions and context closure verified")
    else:desktop()
