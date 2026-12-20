"""Inspect only application windows launched in a disposable owned process tree."""
import argparse
from collections import Counter
import ctypes
import json
import os
from pathlib import Path
import sys
import time

import win32gui
from win32process import GetWindowThreadProcessId

sys.path.insert(0,str((Path(__file__).resolve().parents[1]/"research/g2-holdout-v1")))
from owned import OwnedTree, candidates


def census(tree, window):
    root=window["handle"]
    assert tree.owns(window["pid"])
    children=[]
    win32gui.EnumChildWindows(root,lambda handle,_: children.append(handle),None)
    owned_classes=Counter()
    foreign=0
    for handle in children:
        if not win32gui.IsWindow(handle) or not win32gui.IsChild(root,handle):
            continue
        _,pid=GetWindowThreadProcessId(handle)
        if tree.owns(pid):
            owned_classes[win32gui.GetClassName(handle)]+=1
        else:
            foreign+=1
    assert tree.owns(window["pid"])
    return {"class":window["class"],"root_is_descendant_process":window["pid"]!=tree.pid,
            "owned_child_classes":dict(owned_classes),"foreign_children":foreign}


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("app",choices=("task_manager","resource_monitor","powershell_ise","internet_options"))
    args=parser.parse_args()
    if not __debug__ or os.environ.get("OPENDIVE_PHYSICAL_VALIDATION")!="1" or ctypes.windll.shell32.IsUserAnAdmin():
        raise SystemExit("non-elevated physical development session required")
    path=Path(__file__).resolve().parents[1]/"research/g2-holdout-v1/manifest.json"
    app=next(row for row in json.loads(path.read_text(encoding="utf-8"))["apps"] if row["id"]==args.app)
    args_expanded=[os.path.expandvars(arg) for arg in app["args"]]
    assert all("{fixture}" not in arg for arg in args_expanded)
    tree=OwnedTree(os.path.expandvars(app["exe"]),args_expanded)
    try:
        time.sleep(4)
        windows=candidates(tree,lambda w:True)
        print(json.dumps({"app":args.app,"roots":[census(tree,w) for w in windows]}),flush=True)
    finally:
        assert tree.close()


if __name__=="__main__":
    main()

