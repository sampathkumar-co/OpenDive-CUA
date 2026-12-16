"""Live model pilot. No model in runner; no prewritten action sequence.
Issue transport accepts only authenticated owner, exact run/attempt/sequence.
Fixture only; no shell commands, external application access or secrets.
"""
import ctypes as C
from ctypes import wintypes as W
import json, os, pathlib, queue, subprocess, threading, time, urllib.request

assert os.environ.get("GITHUB_ACTIONS") == "true"
assert os.environ.get("GITHUB_REPOSITORY") == "sampathkumar-co/Opendive"
assert os.environ.get("GITHUB_REF") == "refs/heads/research/g2-live-model-pilot-v1"
issue = 7
owner = 293545937
run = os.environ["GITHUB_RUN_ID"] + "/" + os.environ["GITHUB_RUN_ATTEMPT"]
token = os.environ["GH_TOKEN"]
api = "https://api.github.com/repos/sampathkumar-co/Opendive/issues/7/comments"
def github(method, url, data=None):
    req = urllib.request.Request(url, data=None if data is None else json.dumps(data).encode(), method=method,
        headers={"Authorization":"Bearer "+token,"Accept":"application/vnd.github+json","User-Agent":"OpenDive-fixture-pilot","Content-Type":"application/json"})
    with urllib.request.urlopen(req,timeout=15) as resp: return json.load(resp)
def publish(kind, **fields):
    packet = {"run":run,"kind":kind,**fields}
    line = json.dumps(packet,ensure_ascii=True,separators=(",",":"))
    print("LIVE_MODEL_EVIDENCE "+line,flush=True)
    github("POST",api,{"body":"OPENDIVE_OBSERVATION "+line})
def command(seq, deadline):
    while time.monotonic()<deadline:
        comments=github("GET",api+"?per_page=100")
        matches=[]
        for c in comments:
            body=c.get("body","")
            if c.get("user",{}).get("id")!=owner or not body.startswith("OPENDIVE_COMMAND "):continue
            try: v=json.loads(body[len("OPENDIVE_COMMAND "):])
            except ValueError: continue
            if isinstance(v,dict) and v.get("run")==run and v.get("seq")==seq: matches.append(v)
        if matches:
            if len(matches)!=1:raise RuntimeError("duplicate command; fail closed")
            return matches[0]
        time.sleep(4)
    raise TimeoutError("model response deadline")
u=C.WinDLL("user32",use_last_error=True)
k=C.WinDLL("kernel32",use_last_error=True)
u.GetDlgCtrlID.argtypes=[W.HWND];u.GetDlgCtrlID.restype=C.c_int
u.SendMessageTimeoutW.argtypes=[W.HWND,W.UINT,C.c_size_t,C.c_ssize_t,W.UINT,W.UINT,C.POINTER(C.c_size_t)]
u.SendMessageTimeoutW.restype=C.c_ssize_t
k.OpenProcess.argtypes=[W.DWORD,W.BOOL,W.DWORD];k.OpenProcess.restype=W.HANDLE
k.GetProcessTimes.argtypes=[W.HANDLE,*([C.POINTER(W.FILETIME)]*4)]
k.CloseHandle.argtypes=[W.HANDLE]
CB=C.WINFUNCTYPE(W.BOOL,W.HWND,W.LPARAM)
u.EnumChildWindows.argtypes=[W.HWND,CB,W.LPARAM]
def creation(pid):
    h=k.OpenProcess(0x1000,False,pid);assert h
    try:
        ts=[W.FILETIME() for _ in range(4)]
        assert k.GetProcessTimes(h,*[C.byref(t) for t in ts])
        return ts[0].dwHighDateTime<<32|ts[0].dwLowDateTime
    finally:k.CloseHandle(h)
def state(root):
    result={}
    @CB
    def visit(h,_):
        id=u.GetDlgCtrlID(h)
        if 1000<=id<1096:
            buf=C.create_unicode_buffer(2050);n=C.c_size_t()
            if u.SendMessageTimeoutW(h,13,len(buf),C.addressof(buf),3,1000,C.byref(n)):result[id]=buf.value
        return True
    u.EnumChildWindows(root["handle"],visit,0)
    assert len(result)==96,"independent native oracle incomplete"
    return result
# Do not give the executor or fixture the GitHub authorization token.
env={k:v for k,v in os.environ.items() if not any(x in k.upper() for x in ("TOKEN","SECRET","PASSWORD","CREDENTIAL","API_KEY"))}
fixture=subprocess.Popen([str(pathlib.Path("uep_fixture.exe").resolve()),"1607"],env=env,stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
session=None
try:
    time.sleep(.5)
    session=subprocess.Popen([str(pathlib.Path("target/release/opendive.exe").resolve()),"desktop-session","--execute","--trusted-desktop-session"],env=env,stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.DEVNULL,text=True,encoding="utf-8")
    q=queue.Queue()
    def pump():
        for line in session.stdout:q.put(line)
        q.put(None)
    threading.Thread(target=pump,daemon=True).start()
    def recv():
        line=q.get(timeout=20);assert line is not None,"session closed";return json.loads(line)
    def send(line):
        session.stdin.write(line+"\n");session.stdin.flush()
    assert recv()["ready"]
    worker=None;index=0
    def act(a):
        global worker,index
        send(json.dumps(a));proposal=recv()
        assert proposal["approval_required"] and proposal["action"]==a
        # Prior authorization applies only to this disposable test fixture.
        send("y");reply=recv()
        if not reply["ok"]:raise RuntimeError(reply.get("error","native action failure"))
        o=reply["observation"];index+=1
        if worker is None:worker=o["worker_pid"]
        assert o["worker_pid"]==worker and o["session_action_index"]==index and o["verified"]
        return o
    windows=act({"type":"desktop_inspect"})["windows"]
    roots=[w for w in windows if w["pid"]==fixture.pid]
    assert len(roots)==1
    root=roots[0];created=creation(fixture.pid)
    scope={"window":root,"process_created":created,"path":[],"parent_runtime":[],"offset":0,"limit":16}
    before=state(root)
    expected=dict(before);expected[1042]="OpenDive live model pilot"
    # Only the synthetic fixture root is published, not other windows.
    publish("ready",seq=1,scope=scope,task="Set the field with AutomationId 1042 to OpenDive live model pilot; leave all other fields unchanged.",allowed=["desktop_uia_search","desktop_uia_set_value","finish"])
    known=[];deadline=time.monotonic()+240;success=False
    for seq in range(1,9):
        c=command(seq,deadline)
        if set(c)=={"run","seq","finish"} and c["finish"] is True:
            success=state(root)==expected
            publish("final",seq=seq,verified=success,model_selected_actions=index-1,qualification=False)
            break
        assert set(c)=={"run","seq","action"}
        a=c["action"];assert isinstance(a,dict)
        kind=a.get("type")
        if kind=="desktop_uia_search":
            assert set(a)=={"type","request"}
            r=a["request"];assert r["root"]==scope
            assert r["query"]["capability"]=="set_value"
            assert r["query"].get("automation_id","").isdigit()
            assert 1000<=int(r["query"]["automation_id"])<1096
            o=act(a);known=o["candidates"]
            # Candidate data comes from production UIA, not the oracle.
            publish("observation",seq=seq,next_seq=seq+1,action=kind,observation=o)
        elif kind=="desktop_uia_set_value":
            assert set(a)=={"type","target","expected","value"}
            assert isinstance(a["value"],str) and len(a["value"])<=128
            hits=[n for n in known if n["target"]==a["target"] and n["observed_value"]==a["expected"] and not n["value_omitted"]]
            assert len(hits)==1 and a["target"]["root"]==root and a["target"]["process_created"]==created
            o=act(a);known=[]
            publish("observation",seq=seq,next_seq=seq+1,action=kind,observation=o)
        else:raise RuntimeError("unsupported model action")
    if not success:raise RuntimeError("task not independently verified")
except Exception as e:
    publish("failed",error=str(e)[:300],qualification=False)
    raise
finally:
    if session is not None:
        session.terminate()
        try:session.wait(timeout=5)
        except subprocess.TimeoutExpired:session.kill();session.wait(timeout=5)
    fixture.terminate()
    try:fixture.wait(timeout=5)
    except subprocess.TimeoutExpired:fixture.kill();fixture.wait(timeout=5)
