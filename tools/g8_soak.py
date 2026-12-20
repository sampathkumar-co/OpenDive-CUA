"""Development soak for the integrated Windows workbench and compiled broker.

Use only disposable local data. Every scripted approval is for the fixture's
existing read-only task. Model traffic and historical recording are disabled.
"""
import argparse
import csv
import ctypes as C
from ctypes import wintypes as W
import hashlib
import json
import os
from pathlib import Path
import platform
import re
import subprocess
import tempfile
import time
import tkinter as tk

from operator_app import Workbench, function


class Entry(C.Structure):
    _fields_=[("size",W.DWORD),("usage",W.DWORD),("pid",W.DWORD),("heap",C.c_size_t),
        ("module",W.DWORD),("threads",W.DWORD),("parent",W.DWORD),("base",W.LONG),("flags",W.DWORD),
        ("image",W.WCHAR*260)]


class Counters(C.Structure):
    _fields_=[("size",W.DWORD),("faults",W.DWORD),("peak",C.c_size_t),("working_set",C.c_size_t),
        ("other",C.c_size_t*6)]


class Observer:
    def __init__(self):
        k=C.WinDLL("kernel32",use_last_error=True)
        p=C.WinDLL("psapi",use_last_error=True)
        self.snapshot=function(k,"CreateToolhelp32Snapshot",[W.DWORD,W.DWORD],W.HANDLE)
        self.first=function(k,"Process32FirstW",[W.HANDLE,C.POINTER(Entry)],W.BOOL)
        self.next=function(k,"Process32NextW",[W.HANDLE,C.POINTER(Entry)],W.BOOL)
        self.open=function(k,"OpenProcess",[W.DWORD,W.BOOL,W.DWORD],W.HANDLE)
        self.close=function(k,"CloseHandle",[W.HANDLE],W.BOOL)
        self.times=function(k,"GetProcessTimes",[W.HANDLE]+[C.POINTER(W.FILETIME)]*4,W.BOOL)
        self.memory=function(p,"GetProcessMemoryInfo",[W.HANDLE,C.POINTER(Counters),W.DWORD],W.BOOL)

    def sample(self):
        snapshot=self.snapshot(2,0)
        if not snapshot or snapshot==C.c_void_p(-1).value:
            raise C.WinError(C.get_last_error())
        edges={}
        try:
            entry=Entry(size=C.sizeof(Entry))
            ok=self.first(snapshot,C.byref(entry))
            while ok:
                edges.setdefault(entry.parent,[]).append(entry.pid)
                ok=self.next(snapshot,C.byref(entry))
        finally:
            self.close(snapshot)
        pending=[os.getpid()]
        visited=set()
        result={}
        while pending:
            pid=pending.pop()
            if pid in visited:
                continue
            visited.add(pid)
            pending.extend(edges.get(pid,()))
            handle=self.open(0x1010,False,pid)
            if not handle:
                continue
            try:
                times=[W.FILETIME() for _ in range(4)]
                memory=Counters(size=C.sizeof(Counters))
                if self.times(handle,*map(C.byref,times)) and self.memory(handle,C.byref(memory),memory.size):
                    numbers=[(t.dwHighDateTime<<32)|t.dwLowDateTime for t in times]
                    result[(pid,numbers[0])]=(memory.working_set,(numbers[2]+numbers[3])/10_000_000)
            finally:
                self.close(handle)
        if not result:
            raise RuntimeError("process tree observation unavailable")
        return result,len(visited)-len(result)


def main():
    parser=argparse.ArgumentParser()
    parser.add_argument("binary",type=Path)
    parser.add_argument("evidence",type=Path)
    parser.add_argument("--revision",required=True)
    parser.add_argument("--seconds",type=float,default=28800)
    parser.add_argument("--period",type=float,default=300)
    args=parser.parse_args()
    if os.name!="nt" or not re.fullmatch("[a-f0-9]{40}",args.revision) or args.seconds<60 or args.period<10:
        parser.error("Windows, exact revision, at least 60 seconds and a period of at least 10 seconds are required")
    args.evidence.mkdir(exist_ok=False,parents=True)
    exe=args.binary.resolve(strict=True)
    def emit(log,record):
        log.write(json.dumps(record)+"\n")
        log.flush()
        os.fsync(log.fileno())

    with tempfile.TemporaryDirectory(prefix="opendive-soak-") as td, (args.evidence/"samples.jsonl").open("x",encoding="utf-8") as log:
        rootpath=Path(td)
        workspace=rootpath/"workspace"
        workspace.mkdir()
        (workspace/"soak-ready.txt").write_text("fixture",encoding="utf-8")
        sid=next(csv.reader(subprocess.check_output(["whoami.exe","/user","/fo","csv","/nh"],text=True).splitlines()))[1].strip()
        assert re.fullmatch(r"S-1-(?:\d+-)*\d+",sid)
        subprocess.run(["icacls.exe",str(rootpath),"/grant",f"*{sid}:RX"],check=True,capture_output=True)
        subprocess.run(["icacls.exe",str(workspace),"/grant",f"*{sid}:(OI)(CI)RX","/T"],check=True,capture_output=True)
        observer=Observer()
        root=tk.Tk()
        root.withdraw()
        app=Workbench(root,exe,rootpath/"state")
        app.workspace.set(str(workspace))
        app.task.set("Check if soak-ready.txt exists")
        callback_errors=[]
        root.report_callback_exception=lambda kind,value,trace:callback_errors.append(kind.__name__)
        started=time.monotonic()
        next_task=started+68
        next_sample=started+5
        last_sample=None
        idle_cpu=[]
        idle_ram=[]
        idle_times=[]
        cycles=failures=0
        trial=None
        max_gap=0
        emit(log,{"event":"start","revision":args.revision,"binary_sha256":hashlib.sha256(exe.read_bytes()).hexdigest(),
                  "pid":os.getpid(),"platform":platform.platform(),"logical_cores":os.cpu_count(),
                  "requested_seconds":args.seconds,"workbench":"hidden disposable local filesystem fixture"})
        while time.monotonic()-started<args.seconds or trial is not None:
            root.update()
            now=time.monotonic()
            if callback_errors:
                emit(log,{"event":"callback_failure","kind":callback_errors[-1]})
                failures+=1
                break
            if trial is None and now>=next_task and now-started<args.seconds:
                cycles+=1
                trial=(cycles,now,"cancel" if cycles%5==0 else "verify")
                app.run_button.invoke()
                emit(log,{"event":"cycle_start","n":cycles,"mode":trial[2]})
            elif trial is not None:
                n,begun,mode=trial
                if app.process is None:
                    passed=(mode=="verify" and app.final_verified and app.checks==1 and app.calls==0 or
                            mode=="cancel" and not app.final_verified and app.status.get()=="Stopped")
                    passed=bool(passed and (workspace/"soak-ready.txt").read_text(encoding="utf-8")=="fixture")
                    failures+=int(not passed)
                    emit(log,{"event":"cycle_end","n":n,"mode":mode,"passed":passed,"elapsed_ms":round((now-begun)*1000)})
                    trial=None
                    next_task=now+args.period
                elif app.pending:
                    if mode=="cancel":
                        app.cancel_button.invoke()
                    else:
                        app.allow.invoke()
                if trial is not None and now-begun>35:
                    app.cancel(True)
                    failures+=1
                    emit(log,{"event":"cycle_deadline","n":n})
                    trial=None
                    break
            if now>=next_sample:
                tree,missing=observer.sample()
                elapsed=0 if last_sample is None else now-last_sample[0]
                cpu=None if not elapsed else 100*sum(max(0,t[1]-last_sample[1][p][1])
                    for p,t in tree.items() if p in last_sample[1])/elapsed
                ram=sum(t[0] for t in tree.values())/1048576
                stable_idle=app.process is None and len(tree)==1 and not missing and now-started<=68
                if stable_idle:
                    idle_ram.append(ram)
                    idle_times.append(now)
                    if cpu is not None:
                        idle_cpu.append(cpu)
                emit(log,{"event":"sample","elapsed_s":round(now-started,3),"gap_s":round(elapsed,3),
                    "working_mib":ram,"one_core_cpu_pct_sampled":cpu,"observed_processes":len(tree),"missing":missing,
                    "idle":stable_idle})
                max_gap=max(max_gap,elapsed)
                last_sample=(now,tree)
                next_sample=now+(1 if now-started<68 else 15)
            time.sleep(.025 if trial else .075)
        if app.process:
            app.cancel(True)
            end=time.monotonic()+4
            while app.process and time.monotonic()<end:
                root.update()
                time.sleep(.02)
        root.destroy()
        observed=time.monotonic()-started
        summary={"revision":args.revision,"observed_seconds":observed,"cycles":cycles,"cycle_failures":failures,
            "longest_sample_gap_s":max_gap,"idle_cpu_samples":len(idle_cpu),"idle_sample_window_s":idle_times[-1]-idle_times[0] if len(idle_times)>1 else 0,
            "idle_max_working_mib":max(idle_ram,default=None),"idle_mean_one_core_cpu_pct":sum(idle_cpu)/len(idle_cpu) if idle_cpu else None,
            "eight_hours_observed":observed>=28800 and max_gap<90 and not failures,"qualification":False}
        emit(log,{"event":"summary",**summary})
        (args.evidence/"summary.json").write_text(json.dumps(summary,indent=2),encoding="utf-8")
        print(json.dumps(summary))
        return int(failures!=0)


if __name__=="__main__":
    raise SystemExit(main())
