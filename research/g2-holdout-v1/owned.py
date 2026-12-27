"""Bounded, supervised Windows application discovery for interactive tests."""
import os,subprocess,time,uuid
from capabilities import suggest
import win32api,win32con,win32gui,win32job,win32process

class OwnedTree:
    def __init__(self,exe,args):
        self.job=win32job.CreateJobObject(None,str(uuid.uuid4()))
        info=win32job.QueryInformationJobObject(self.job,win32job.JobObjectExtendedLimitInformation)
        info["BasicLimitInformation"]["LimitFlags"]|=win32job.JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
        win32job.SetInformationJobObject(self.job,win32job.JobObjectExtendedLimitInformation,info)
        pi=win32process.CreateProcess(exe,subprocess.list2cmdline([exe,*args]),None,None,False,
                                      win32con.CREATE_SUSPENDED,None,os.path.dirname(exe),win32process.STARTUPINFO())
        self.proc,thread,self.pid,_=pi
        try:
            win32job.AssignProcessToJobObject(self.job,self.proc)
            if not win32job.IsProcessInJob(self.proc,self.job):raise RuntimeError("job membership missing")
            if win32process.ResumeThread(thread)!=1:raise RuntimeError("suspended launch failed")
        except BaseException:
            win32api.TerminateProcess(self.proc,1)
            raise
        finally:thread.Close()
    def pids(self):
        return set(win32job.QueryInformationJobObject(self.job,win32job.JobObjectBasicProcessIdList))
    def owns(self,pid):
        if pid not in self.pids():return False
        try:
            p=win32api.OpenProcess(0x1000,False,pid)
            try:return bool(win32job.IsProcessInJob(p,self.job))
            finally:p.Close()
        except win32api.error:return False
    def close(self):
        try:
            if self.pids():win32job.TerminateJobObject(self.job,0)
            for _ in range(60):
                if not self.pids():return True
                time.sleep(.05)
            return False
        finally:
            self.job.Close()
            self.proc.Close()

def candidates(tree,eligible):
    ids=tree.pids()
    result=[]
    def visit(h,_):
        pid=win32process.GetWindowThreadProcessId(h)[1]
        if pid not in ids or not tree.owns(pid) or not win32gui.IsWindowVisible(h):return True
        w=dict(handle=h,pid=pid)
        if not eligible(w) or win32gui.IsIconic(h):return True
        left,top,right,bottom=win32gui.GetClientRect(h)
        if right<=left or bottom<=top:return True
        name=win32gui.GetWindowText(h)
        if not name.strip():return True
        w.update(name=name)
        w["class"]=win32gui.GetClassName(h)
        if win32process.GetWindowThreadProcessId(h)[1]!=pid:raise RuntimeError("window changed")
        result.append(w)
        return True
    win32gui.EnumWindows(visit,None)
    return result

def resolve(tree,eligible,session,goal,row):
    # Stable owned roots plus exact semantic evidence. Do not select by order,
    # foreground, size, process name or window title alone.
    deadline=time.monotonic()+10
    previous=[]
    observations=0
    while time.monotonic()<deadline and observations<16:
        if not tree.pids():raise RuntimeError("no live supervised process")
        time.sleep(.35)
        try:roots=candidates(tree,eligible)
        except win32api.error:
            previous=[]
            continue
        row["window_count"]=len(roots)
        row["descendant_roots"]=sum(w["pid"]!=tree.pid for w in roots)
        if roots and len(roots)<=4 and roots==previous:
            matches=[]
            for root in roots:
                if observations>=16:raise RuntimeError("observation budget")
                observations+=1
                req=dict(type="desktop_uia_observe_role",window=root,role=goal["role"])
                if "name" in goal:req.update(type="desktop_uia_observe_named",name=goal["name"])
                obs=session.act(req)
                # One bounded, read-only discovery fallback. A fuzzy result
                # cannot change the frozen selector or become an approved target.
                if observations>=4 and not obs["controls"] and "name" in goal and "review" not in row and observations<15:
                    row["review"]=None
                    observations+=1
                    alt=session.act(dict(type="desktop_uia_observe_role",window=root,role=goal["role"]))
                    row["role_count"]=len(alt["controls"])
                    row["review"]=suggest(alt["controls"],goal)
                for control in obs["controls"]:
                    target=control["target"]
                    assert target["root"]==root and target["role"]==goal["role"]
                    if "name" not in goal or target["name"]==goal["name"]:
                        matches.append((root,control))
            row["observations"]=observations
            row["matches"]=len(matches)
            if len(matches)>1:raise RuntimeError("ambiguous control across owned roots")
            if len(matches)==1 and candidates(tree,eligible)==roots:
                w,c=matches[0]
                row["owned_descendant"]=w["pid"]!=tree.pid
                return w,c,roots
        previous=roots
    raise RuntimeError("no stable unique match" if observations else "owned window unavailable")
