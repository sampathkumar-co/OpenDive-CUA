"""Verify native-first perception routing on an owned Win32 checkbox."""
import ctypes as C
import json
import os
from pathlib import Path
import queue
import subprocess
import sys
import threading

import win32con as wc
import win32gui as gui
from test_icon_goal import canvas


def check(exe):
    stop = threading.Event()
    ready = queue.Queue()
    thread = threading.Thread(target=canvas, args=(stop, ready, True))
    thread.start()
    try:
        hwnd, state = ready.get(timeout=10)
        times = [C.c_uint64() for _ in range(4)]
        assert C.windll.kernel32.GetProcessTimes(C.c_void_p(-1), *[C.byref(x) for x in times])
        window = {"handle":hwnd,"pid":os.getpid(),"name":gui.GetWindowText(hwnd),"class":gui.GetClassName(hwnd)}
        scope = {"window":window,"process_created":times[0].value,"path":[],"parent_runtime":[],"offset":0,"limit":16}
        capture = {"window":window,"process_created":times[0].value}
        env = dict(os.environ,OPENDIVE_LOCAL_PYTHON=sys.executable,OPENDIVE_LOCAL_MODEL="Qwen/Qwen2.5-VL-7B-Instruct")
        args = [exe,"desktop-session","--execute","--trusted-desktop-session","--goals","--local-visual-model"]
        for mode in ("native","mismatch","absent"):
            cap = dict(capture)
            if mode == "mismatch":
                cap["process_created"] += 1
            request = {"request":"visual_model","ground":{"capture":cap,"query":"turn on preview"},
                "native":{"scope":scope,"query":{"name":"Enable preview" if mode!="absent" else "No such target",
                 "role_hint":50002,"capability":"toggle"},"desired":{"kind":"toggle_observed","value":True}}}
            with subprocess.Popen(args,stdin=subprocess.PIPE,stdout=subprocess.PIPE,text=True,encoding="utf8",env=env) as p:
                def send(line):
                    p.stdin.write(line+"\n")
                    p.stdin.flush()
                try:
                    start=json.loads(p.stdout.readline())
                    assert start["offline_model"]["model"]==env["OPENDIVE_LOCAL_MODEL"]
                    assert start["offline_model"]["review_only"]
                    assert not start["offline_model"]["runtime"]["can_attempt"],"fixture needs unavailable offline runtime"
                    send(json.dumps(request))
                    actions=[]
                    for line in p.stdout:
                        event=json.loads(line)
                        if event.get("approval_required"):
                            action=event["action"]
                            kind=action["type"]
                            assert kind in ("desktop_uia_search","desktop_uia_observed_transition"),event
                            assert mode=="native" or (mode=="absent" and kind=="desktop_uia_search")
                            actions.append(kind)
                            send("y")
                        elif event.get("goal_done"):
                            print(json.dumps({"mode":mode,"actions":actions,"event":event}),flush=True)
                            if mode=="native":
                                assert event["ok"] and event["observation"]["route"]=="G2"
                                assert event["observation"]["model_calls"]==0
                                assert actions.count("desktop_uia_observed_transition")==1
                            elif mode=="mismatch":
                                assert not event["ok"] and "scope mismatch" in event["error"] and not actions
                            else:
                                assert not event["ok"] and "offline model dependencies" in event["error"]
                                assert actions and all(a=="desktop_uia_search" for a in actions)
                            assert gui.SendMessage(state["check"],wc.BM_GETCHECK,0,0)==wc.BST_CHECKED
                            break
                    else:
                        raise AssertionError("missing routed outcome")
                finally:
                    p.stdin.close()
                    p.wait(timeout=8)
    finally:
        stop.set()
        thread.join(5)


if __name__=="__main__":
    if not __debug__ or os.environ.get("OPENDIVE_PHYSICAL_VALIDATION")!="1":
        raise SystemExit("physical development opt-in required")
    check(str(Path(sys.argv[1]).resolve(strict=True)))
