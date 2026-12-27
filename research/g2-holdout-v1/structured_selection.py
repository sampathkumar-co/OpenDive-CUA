"""Goal-mode client for disposable, owned fixtures, not a general auto-approver."""
import ctypes as C,json
from ctypes import wintypes as W
from replay_session import Session

def process_created(tree,pid):
    assert tree.owns(pid)
    kernel=C.WinDLL("kernel32",use_last_error=True)
    kernel.OpenProcess.argtypes=[W.DWORD,W.BOOL,W.DWORD]
    kernel.OpenProcess.restype=W.HANDLE
    kernel.GetProcessTimes.argtypes=[W.HANDLE]+[C.POINTER(W.FILETIME)]*4
    kernel.GetProcessTimes.restype=W.BOOL
    kernel.CloseHandle.argtypes=[W.HANDLE]
    h=kernel.OpenProcess(0x1000,False,pid)
    assert h,"cannot read owned process identity"
    try:
        a,b,c,d=(W.FILETIME() for _ in range(4))
        assert kernel.GetProcessTimes(h,*[C.byref(x) for x in (a,b,c,d)])
        return (a.dwHighDateTime<<32)|a.dwLowDateTime
    finally:kernel.CloseHandle(h)

def select_goal(session,root,created,role,name,route,check_target,
                before_write,expected_error=None,decline=False):
    """Exactly two approvals for a successful goal. Never retry a write."""
    scope=dict(window=root,process_created=created,path=[],parent_runtime=[],offset=0,limit=16)
    goal=dict(scope=scope,query=dict(capability="select",name=name,role_hint=role),
              desired=dict(kind="select"))
    request=dict(request="goal",goal=goal)
    def send(v):
        session.p.stdin.write(v+"\n");session.p.stdin.flush()
    send(json.dumps(request))
    first=session.read()
    assert first["approval_required"] and first["step"]==1
    assert first["action"]==dict(type="desktop_scoped_selection_observe",scope=scope,role=role,name=name)
    send("y")
    observed=session.read()
    if not observed["ok"]:
        assert expected_error and expected_error in observed["error"]
        done=session.read()
        assert done["goal_done"] and not done["ok"] and expected_error in done["error"]
        return dict(refused=True,approvals=1)
    assert observed["step"]==1
    o=observed["observation"]
    assert o["verified"] and o["authorization"]=="proposal_only" and o["input_dispatched"] is False and o["task_outcome_verified"] is False
    assert o["session_action_index"]==1
    action=o["action"];t=action["target"]
    assert action["type"]==route and t["root"]==root and t["process_created"]==created and t["name"]==name and t["role"]==role
    check_target(t)
    prompt=session.read()
    assert prompt["approval_required"] and prompt["step"]==2 and prompt["action"]==action
    before_write()
    send("n" if decline else "y")
    event=session.read()
    if decline:
        assert event["goal_done"] and not event["ok"] and "action declined" in event["error"]
        return dict(refused=True,approvals=2)
    if not event["ok"]:
        assert expected_error and expected_error in event["error"]
        done=session.read()
        assert done["goal_done"] and not done["ok"] and expected_error in done["error"]
        return dict(refused=True,approvals=2)
    assert not expected_error and event["step"]==2
    reply=event["observation"]
    assert reply["verified"] and reply["worker_pid"]==o["worker_pid"] and reply["session_action_index"]==2
    done=session.read()
    assert done["goal_done"] and done["ok"]
    result=done["observation"]
    assert result["verified"] and result["selection_negotiated"] and result["automatic_approval"] is False
    assert result["result"]==reply
    return dict(verified=True,approvals=2,dispatch_us=reply["dispatch_us"])
