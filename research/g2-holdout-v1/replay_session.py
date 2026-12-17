"""Protocol client for opt-in, disposable replay fixtures only."""
import ctypes as C,queue,threading,pathlib,json,subprocess
from ctypes import wintypes as W
u=C.WinDLL("user32",use_last_error=True)
u.GetWindowThreadProcessId.argtypes=[W.HWND,C.POINTER(W.DWORD)]
u.GetWindow.argtypes=[W.HWND,W.UINT];u.GetWindow.restype=W.HWND
u.IsWindowEnabled.argtypes=[W.HWND]
u.GetLastActivePopup.argtypes=[W.HWND];u.GetLastActivePopup.restype=W.HWND
def eligible(w):
    # Never target a disabled owner behind an active modal dialog.
    h=w["handle"]
    if not u.IsWindowEnabled(h):return False
    seen=set()
    while h and len(seen)<8:
        if h in seen:return False
        seen.add(h)
        owner=u.GetWindow(h,4)
        if not owner:return True
        pid=W.DWORD()
        if not u.GetWindowThreadProcessId(owner,C.byref(pid)) or pid.value!=w["pid"]:return False
        if u.IsWindowEnabled(owner) or u.GetLastActivePopup(owner)!=h:return False
        h=owner
    return False
class Session:
    def __init__(self,binary,goals=False):self.binary=binary;self.goals=goals
    def __enter__(self):
        self.p=subprocess.Popen([self.binary,"desktop-session","--execute","--trusted-desktop-session"]+(["--goals"] if self.goals else []),stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.DEVNULL,text=True,encoding="utf-8")
        self.q=queue.Queue()
        def pump():
            for l in self.p.stdout:self.q.put(l)
            self.q.put(None)
        threading.Thread(target=pump,daemon=True).start()
        self.pid=None;self.seq=0
        assert self.read()["ready"];return self
    def read(self):
        line=self.q.get(timeout=20)
        if line is None:raise RuntimeError("executor session ended")
        return json.loads(line)
    def act(self,action):
        self.p.stdin.write(json.dumps(action)+"\n");self.p.stdin.flush()
        approval=self.read();assert approval["approval_required"] and approval["action"]==action
        self.p.stdin.write("y\n");self.p.stdin.flush()
        event=self.read()
        if not event["ok"]:raise RuntimeError(event)
        o=event["observation"];self.seq+=1
        if self.pid is None:self.pid=o["worker_pid"]
        assert o["worker_pid"]==self.pid and o["session_action_index"]==self.seq
        return o
    def __exit__(self,*_):
        self.p.stdin.close()
        try:self.p.wait(timeout=10)
        except subprocess.TimeoutExpired:self.p.kill();self.p.wait(timeout=5);raise
def oracle(root,goal):
    import sys
    payload=json.dumps([root["handle"],root["pid"],goal])
    r=subprocess.run([sys.executable,str(pathlib.Path(__file__).with_name("oracle.py")),payload],
                     capture_output=True,text=True,encoding="utf-8",timeout=20)
    if r.returncode:raise RuntimeError("oracle unavailable: "+r.stderr[-500:])
    matches=json.loads(r.stdout)
    assert len(matches)==1,("oracle match count",len(matches))
    return matches[0]
