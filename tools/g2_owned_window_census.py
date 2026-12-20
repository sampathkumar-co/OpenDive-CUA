"""Inspect only application windows launched in a disposable owned process tree."""
import argparse
from collections import Counter
import ctypes
import json
import os
import subprocess
from pathlib import Path
import sys
import time

import win32gui
from win32process import GetWindowThreadProcessId

sys.path.insert(0,str((Path(__file__).resolve().parents[1]/"research/g2-holdout-v1")))
from owned import OwnedTree, candidates
from oracle import U, CreateObject


def census(tree, window, names, msaa_probe):
    root=window["handle"]
    assert tree.owns(window["pid"])
    children=[]
    win32gui.EnumChildWindows(root,lambda handle,_: children.append(handle),None)
    owned_classes=Counter()
    visible_classes=Counter()
    branches=[]
    foreign=0
    automation=CreateObject(U.CUIAutomation, interface=U.IUIAutomation)
    same_process=automation.CreatePropertyCondition(U.UIA_ProcessIdPropertyId,window["pid"])
    for handle in children:
        if not win32gui.IsWindow(handle) or not win32gui.IsChild(root,handle):
            continue
        _,pid=GetWindowThreadProcessId(handle)
        if tree.owns(pid):
            cls=win32gui.GetClassName(handle)
            owned_classes[cls]+=1
            if win32gui.IsWindowVisible(handle) and win32gui.IsWindowEnabled(handle):
                visible_classes[cls]+=1
                if cls in ("SysTabControl32","DirectUIHWND","Windows.UI.Core.CoreWindow") and pid==window["pid"] and len(branches)<16:
                    element=automation.ElementFromHandle(handle)
                    assert element.CurrentProcessId==pid
                    nodes=element.FindAll(U.TreeScope_Descendants,same_process)
                    exact=0
                    for index in range(min(nodes.Length,256)):
                        node=nodes.GetElement(index)
                        if (node.CurrentProcessId==pid and node.CurrentIsEnabled
                                and not node.CurrentIsPassword and not node.CurrentIsOffscreen
                                and node.CurrentName in names):
                            exact+=1
                    branch={"class":cls,"root_role":element.CurrentControlType,
                            "uia_descendants":nodes.Length,"scan_complete":nodes.Length<=256,
                            "exact_visible_names":exact}
                    if msaa_probe and cls=="SysTabControl32" and tree.owns(pid):
                        result=subprocess.run([str(msaa_probe),str(root),str(handle),str(pid)],
                                              timeout=10,capture_output=True,text=True)
                        visible=[]
                        for record in result.stdout.splitlines():
                            if not record.startswith("MSAA_CHILD "):
                                continue
                            fields,label=record.split(" name=",1)
                            state=int(fields.rsplit(" state=",1)[1])
                            if not state&(1|0x8000|0x10000|0x20000000):
                                visible.append(label)
                        branch.update(msaa_exit=result.returncode,msaa_visible_children=len(visible),
                                      msaa_exact_visible_names=sum(label in names for label in visible))
                    branches.append(branch)
        else:
            foreign+=1
    assert tree.owns(window["pid"])
    return {"class":window["class"],"root_is_descendant_process":window["pid"]!=tree.pid,
            "owned_child_classes":dict(owned_classes),"visible_enabled_classes":dict(visible_classes),
            "visible_branches":branches,"foreign_children":foreign}


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("app",choices=("task_manager","resource_monitor","powershell_ise","internet_options"))
    parser.add_argument("--msaa-probe",type=Path)
    args=parser.parse_args()
    if not __debug__ or os.environ.get("OPENDIVE_PHYSICAL_VALIDATION")!="1" or ctypes.windll.shell32.IsUserAnAdmin():
        raise SystemExit("non-elevated physical development session required")
    path=Path(__file__).resolve().parents[1]/"research/g2-holdout-v1/manifest.json"
    app=next(row for row in json.loads(path.read_text(encoding="utf-8"))["apps"] if row["id"]==args.app)
    args_expanded=[os.path.expandvars(arg) for arg in app["args"]]
    assert all("{fixture}" not in arg for arg in args_expanded)
    msaa_probe=args.msaa_probe.resolve(strict=True) if args.msaa_probe else None
    tree=OwnedTree(os.path.expandvars(app["exe"]),args_expanded)
    try:
        time.sleep(4)
        windows=candidates(tree,lambda w:True)
        print(json.dumps({"app":args.app,"roots":[census(tree,w,{goal["name"] for goal in app["goals"] if "name" in goal},msaa_probe) for w in windows]}),flush=True)
    finally:
        assert tree.close()


if __name__=="__main__":
    main()

