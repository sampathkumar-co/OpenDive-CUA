"""Independent physical synthetic glyph development checks. No network or global input."""
import ctypes as C
import json
import os
import queue
import subprocess
import sys
import threading
import time
import win32con as wc
import win32event
import win32gui as gui

RESET=wc.WM_APP+71

def canvas(stop,ready,with_checkbox=False):
    assert C.windll.user32.SetThreadDpiAwarenessContext(C.c_void_p(-4))
    cls=gui.WNDCLASS()
    cls.hInstance=gui.GetModuleHandle(None)
    cls.lpszClassName="VisualGlyphDevelopment"
    cls.hbrBackground=wc.COLOR_WINDOW+1
    dark=gui.CreateSolidBrush(0)
    white=gui.CreateSolidBrush(0xffffff)
    font=gui.LOGFONT()
    font.lfHeight=-42
    font.lfFaceName="Arial"
    face=gui.CreateFontIndirect(font)
    state={"size":0,"writes":0}
    def proc(h,m,w,l):
        if m==RESET:
            state.update(size=w,writes=0,done=False)
            gui.InvalidateRect(h,None,True)
            gui.UpdateWindow(h)
            return 1
        if m==wc.WM_LBUTTONUP:
            state["writes"]+=1
            x,y=l&65535,(l>>16)&65535
            state["done"]=abs(x-230)<6 and abs(y-156)<6
            gui.InvalidateRect(h,None,True)
            gui.UpdateWindow(h)
            return 0
        if m==wc.WM_PAINT:
            dc,ps=gui.BeginPaint(h)
            try:
                gui.FillRect(dc,(0,0,800,480),white)
                for cx,k in [(230,1 if state["size"]>=4 else state["size"]),(480,1 if state["size"]>=4 else 0)]:
                    if k:
                        gui.FillRect(dc,(cx-5*k,156-2*k,cx+5*k,156+2*k),dark)
                        gui.FillRect(dc,(cx-2*k,156-5*k,cx+2*k,156+5*k),dark)
                gui.FillRect(dc,(600,135,630,165),dark)
                if state["size"]==9:
                    gui.FillRect(dc,(600,180,630,210),dark)
                if state["size"]>=5:
                    old=gui.SelectObject(dc,face)
                    gui.DrawText(dc,"Export",-1,(250,131,465,182),wc.DT_LEFT)
                    if state["size"]==7:
                        gui.DrawText(dc,"Export",-1,(505,201,740,252),wc.DT_LEFT)
                    gui.SelectObject(dc,old)
                if state.get("done"):
                    old=gui.SelectObject(dc,face)
                    gui.DrawText(dc,"Completed",-1,(50,260,440,350),wc.DT_LEFT)
                    gui.SelectObject(dc,old)
            finally:
                gui.EndPaint(h,ps)
            return 0
        return gui.DefWindowProc(h,m,w,l)
    cls.lpfnWndProc=proc
    gui.RegisterClass(cls)
    h=gui.CreateWindowEx(wc.WS_EX_APPWINDOW,cls.lpszClassName,"OpenDive disposable glyph",
                         wc.WS_POPUP,80,40,800,480,0,0,cls.hInstance,None)
    try:
        if with_checkbox:
            state["check"]=gui.CreateWindow("Button","Enable preview",wc.WS_CHILD|wc.WS_VISIBLE|wc.BS_AUTOCHECKBOX,
                                             36,370,250,42,h,101,cls.hInstance,None)
        gui.ShowWindow(h,wc.SW_SHOW)
        try:gui.SetForegroundWindow(h)
        except Exception:pass
        ready.put((h,state))
        while not stop.is_set():
            win32event.MsgWaitForMultipleObjects((),False,20,wc.QS_ALLINPUT)
            gui.PumpWaitingMessages()
    finally:
        gui.DestroyWindow(h)
        gui.UnregisterClass(cls.lpszClassName,cls.hInstance)
        for obj in [dark,white,face]:gui.DeleteObject(obj)

def run(exe):
    stop=threading.Event()
    ready=queue.Queue()
    thread=threading.Thread(target=canvas,args=(stop,ready))
    thread.start()
    try:
        h,state=ready.get(timeout=8)
        end=time.monotonic()+40
        while gui.GetForegroundWindow()!=h and time.monotonic()<end:time.sleep(.1)
        assert gui.GetForegroundWindow()==h
        times=[C.c_uint64() for _ in range(4)]
        assert C.windll.kernel32.GetProcessTimes(C.c_void_p(-1),*[C.byref(t) for t in times])
        root=dict(handle=h,pid=os.getpid(),name=gui.GetWindowText(h),class_=gui.GetClassName(h))
        root["class"]=root.pop("class_")
        template="".join("000000" if 1<=x<=10 and 1<=y<=10 and (4<=x<8 or 4<=y<8)
                         else "ffffff" for y in range(12) for x in range(12))
        ref=dict(window=root,process_created=times[0].value,width=12,height=12,rgb_hex=template,scaled_glyph=True)
        frame=dict(request="icon_goal",goal=dict(reference=ref,witness="Completed"))
        args=[exe,"desktop-session","--execute","--trusted-desktop-session","--goals","--visual-input"]
        for size in [1,2,3,4,0,5,6,7,8]:
            frame["goal"].pop("right_label",None)
            if size>=5:
                frame["goal"]["right_label"]="Missing" if size==6 else "Export"
            assert gui.SendMessage(h,RESET,size,0)==1
            time.sleep(.15)
            with subprocess.Popen(args,stdin=subprocess.PIPE,stdout=subprocess.PIPE,text=True,encoding="utf8") as p:
                def send(data):
                    p.stdin.write(data+"\n")
                    p.stdin.flush()
                try:
                    assert json.loads(p.stdout.readline())["ready"]
                    send(json.dumps(frame))
                    count=0
                    for line in p.stdout:
                        e=json.loads(line)
                        if e.get("approval_required"):
                            a=e["action"]
                            r=a["request"]
                            if a["type"]=="desktop_visual_reference":assert r==ref
                            elif a["type"]=="desktop_visual_ground":
                                assert size>=5 and r["query"]==frame["goal"]["right_label"] and r["window"]==root
                            else:
                                assert a["type"]=="desktop_visual_click" and size in (1,2,3,5)
                                assert r["window"]==root and r["process_created"]==ref["process_created"]
                                assert r["witness"]=="Completed" and not r.get("foreground_pointer")
                                n=1 if size>=4 else size
                                assert r["target"]==dict(x=230-n*5,y=156-n*5,width=10*n,height=10*n)
                                count+=1
                            send("y")
                        elif e.get("goal_done"):
                            print(json.dumps(dict(size=size,oracle=state,goal=e)),flush=True)
                            success=size in (1,2,3,5)
                            assert e["ok"]==success and state["writes"]==count==int(success)
                            assert state["done"]==success
                            if not success:assert any(reason in e["error"] for reason in ("no unique graphical reference","icon label missing"))
                            break
                        else:
                            v=e["observation"]
                            print(json.dumps({k:v.get(k) for k in ("adapter","status","observation_us","perception_us")}),flush=True)
                            if size==8 and v.get("adapter")=="wgc_scaled_glyph":
                                # Only the pixels change. Scope, glyph and OCR anchor stay put.
                                assert gui.SendMessage(h,RESET,9,0)==1
                    else:raise AssertionError("missing outcome")
                finally:
                    p.stdin.close()
                    p.wait(timeout=6)
    finally:
        stop.set()
        thread.join(5)

if __name__=="__main__":
    if not __debug__ or os.environ.get("OPENDIVE_PHYSICAL_VALIDATION")!="1":sys.exit("physical opt-in required")
    run(sys.argv[1])
