"""Development OLE drag probe, only for a disposable interactive desktop.
Build OleProbe.cs with csc /target:exe /reference:System.Windows.Forms.dll /reference:System.Drawing.dll.
Moves pointer within two owned fixture windows. No clipboard or filesystem payload.
"""
import ctypes as C
import json
import os
import pathlib
import subprocess as sp
import sys
import time
import uuid

import win32gui as gui
from win32process import GetWindowThreadProcessId

# This harness answers approvals itself. Plain piped input is refused by default.
os.environ.setdefault("OPENDIVE_SUPERVISED_STDIN", "1")

def run(binary, fixture, case):
    token = "test-" + uuid.uuid4().hex[:12]
    print(case,token+" source",flush=True)
    with sp.Popen([fixture,token],stdout=sp.PIPE,text=True) as child:
        original = gui.GetCursorPos()
        destination = None
        try:
            deadline = time.monotonic() + 45
            while time.monotonic() < deadline:
                a = gui.FindWindow(None,token+" source")
                b = gui.FindWindow(None,token[5:11]+" destination")
                if a and b and case!="positive": break
                if a and b and gui.GetForegroundWindow()==a:
                    break
                time.sleep(.1)
            assert a and b and (case!="positive" or gui.GetForegroundWindow()==a), "owned fixture lacks foreground"
            time.sleep(.3)
            def owned(h):
                assert child.poll() is None and GetWindowThreadProcessId(h)[1]==child.pid
            def endpoint(h):
                owned(h)
                rc=gui.GetWindowRect(h)
                x=(rc[0]+rc[2])//2
                y=(rc[1]+rc[3])//2
                if case=="positive":assert gui.WindowFromPoint((x,y))==h
                w=dict(handle=h, pid=child.pid, name=gui.GetWindowText(h), **{"class":gui.GetClassName(h)})
                times=[C.c_uint64() for _ in range(4)]
                assert C.windll.kernel32.GetProcessTimes(C.c_void_p(int(child._handle)),*[C.byref(t) for t in times])
                return dict(window=w, hit=w, dpi=C.windll.user32.GetDpiForWindow(h),
                    rect=dict(zip(("left","top","right","bottom"),rc)),point=dict(x=x,y=y),process_created=times[0].value)
            src,dst=endpoint(a),endpoint(b)
            drag=dict(payload_token=token,source=src,destination=dst,expected_destination_title=token+" received")
            if case=="wrong_item":
                drag["payload_token"]="unrelated-item"
            if case=="stale":
                dst["rect"]["left"]-=1
            request=dict(request="cross_window_drag",drag=drag)
            with sp.Popen([binary,"desktop-session","--execute","--trusted-desktop-session",
                    "--goals","--visual-input"],stdin=sp.PIPE,stdout=sp.PIPE,stderr=sp.PIPE,
                    text=True,encoding="utf-8") as p:
                try:
                    assert json.loads(p.stdout.readline())["ready"]
                    p.stdin.write(json.dumps(request)+"\n"); p.stdin.flush()
                    approval=json.loads(p.stdout.readline())
                    if case=="wrong_item":
                        assert approval.get("goal_done") and not approval["ok"] and "payload identity" in approval["error"]
                        assert not approval.get("approval_required")
                        p.communicate(timeout=4)
                        assert p.returncode!=0
                        print(case,approval,flush=True)
                        return
                    assert approval["approval_required"] and approval["kind"]=="cross_window_drag" and approval["drag"]==drag
                    owned(a);owned(b)
                    if case=="positive":
                        assert gui.GetForegroundWindow()==a and gui.WindowFromPoint(tuple(src["point"].values()))==a
                        assert not any(C.windll.user32.GetAsyncKeyState(k)&0x8000 for k in [1,2,4,16,17,18])
                        destination=tuple(dst["point"].values())
                        assert C.windll.user32.SetCursorPos(*src["point"].values())
                        time.sleep(.1)
                    out,err=p.communicate("n\n" if case=="denied" else "y\n",timeout=8)
                except BaseException:
                    p.kill()
                    raise
            print(case,out,err,flush=True)
            time.sleep(.15)
            owned(b)
            title=gui.GetWindowText(b)
        finally:
            if destination and gui.GetCursorPos() in (destination,tuple(src["point"].values())):
                C.windll.user32.SetCursorPos(*original)
            child.terminate()
            trace=child.stdout.read().splitlines()
            print(json.dumps(dict(case=case,trace=trace)),flush=True)
            if case=="wrong_item": assert trace==["ready"]
    if case=="positive":
        assert p.returncode==0 and json.loads(out)["observation"]["verified"]
        assert json.loads(out)["observation"]["payload_token_verified"]
        assert trace==["ready","down","received="+token,"effect=Copy"] and title==token+" received"
    else:
        assert p.returncode!=0 and not json.loads(out)["ok"] and trace==["ready"]
        assert ("declined" if case=="denied" else "geometry") in err

if __name__=="__main__":
    if not __debug__ or os.environ.get("OPENDIVE_PHYSICAL_VALIDATION")!="1":
        raise SystemExit("explicit validation required")
    assert C.windll.user32.SetThreadDpiAwarenessContext(C.c_void_p(-4))
    import hashlib
    print(hashlib.sha256(pathlib.Path(sys.argv[1]).read_bytes()).hexdigest(),flush=True)
    for case in ("denied","stale","wrong_item","positive"):
        run(*map(lambda path:str(pathlib.Path(path).resolve()),sys.argv[1:3]),case)
