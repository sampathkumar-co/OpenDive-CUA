"""G4 physical development probe for full-HD WGC capture.
Self-owned synthetic window only; no monitor capture, retained pixels, model
calls or qualification claims. Independent producer and critical tile oracle.
"""
import ctypes as C
from ctypes import wintypes as W
import json,os,pathlib,queue,subprocess,sys,threading,time
import win32gui as gui
import win32con as wc
import win32event

WIDTH,HEIGHT=1920,1080
TILE=32
UPDATE=wc.WM_APP+71
CRITICAL=[(64+i*64,128) for i in range(8)]
u=C.WinDLL("user32",use_last_error=True)
d=C.WinDLL("dwmapi")
u.SetThreadDpiAwarenessContext.argtypes=[C.c_void_p]
u.SetThreadDpiAwarenessContext.restype=C.c_void_p
d.DwmGetWindowAttribute.argtypes=[W.HWND,W.DWORD,C.c_void_p,W.DWORD]
d.DwmFlush.restype=C.c_long

def fixture(stop,ready):
    previous=u.SetThreadDpiAwarenessContext(C.c_void_p(-4))
    assert previous,"PMv2 DPI unavailable"
    cls=gui.WNDCLASS()
    cls.hInstance=gui.GetModuleHandle(None)
    cls.lpszClassName="OpenDiveFullHDWatchFixture"
    cls.hbrBackground=wc.COLOR_WINDOW+1
    state={"updates":0,"critical":[]}
    dark=gui.CreateSolidBrush(0)
    light=gui.CreateSolidBrush(0xffffff)
    def paint(hwnd):
        dc,ps=gui.BeginPaint(hwnd)
        try:
            gui.FillRect(dc,(0,0,WIDTH,HEIGHT),light)
            if state["updates"]%2:
                gui.FillRect(dc,(32,32,64,64),dark)
            for i in state["critical"]:
                x,y=CRITICAL[i]
                gui.FillRect(dc,(x,y,x+TILE,y+TILE),dark)
        finally:gui.EndPaint(hwnd,ps)
    def proc(hwnd,msg,w,l):
        if msg==wc.WM_PAINT:
            paint(hwnd);return 0
        if msg==UPDATE:
            state["updates"]+=1
            if 1<=w<=len(CRITICAL) and w-1 not in state["critical"]:
                state["critical"].append(w-1)
            gui.InvalidateRect(hwnd,None,False);gui.UpdateWindow(hwnd)
            return state["updates"]
        return gui.DefWindowProc(hwnd,msg,w,l)
    cls.lpfnWndProc=proc
    gui.RegisterClass(cls)
    hwnd=gui.CreateWindowEx(wc.WS_EX_APPWINDOW,cls.lpszClassName,"OpenDive disposable full-HD capture probe",
        wc.WS_POPUP|wc.WS_CLIPCHILDREN,0,0,WIDTH,HEIGHT,0,0,cls.hInstance,None)
    try:
        gui.ShowWindow(hwnd,wc.SW_SHOW);gui.UpdateWindow(hwnd)
        if gui.GetForegroundWindow()!=hwnd:
            try:gui.SetForegroundWindow(hwnd)
            except Exception:pass
        rect=W.RECT()
        assert d.DwmGetWindowAttribute(hwnd,9,C.byref(rect),C.sizeof(rect))==0
        assert (rect.right-rect.left,rect.bottom-rect.top)==(WIDTH,HEIGHT)
        ready.put((hwnd,state))
        while not stop.is_set():
            win32event.MsgWaitForMultipleObjects((),False,20,wc.QS_ALLINPUT)
            gui.PumpWaitingMessages()
    finally:
        gui.DestroyWindow(hwnd);gui.UnregisterClass(cls.lpszClassName,cls.hInstance)
        gui.DeleteObject(dark);gui.DeleteObject(light)
        u.SetThreadDpiAwarenessContext(previous)

def run(exe,continuous=False):
    stop=threading.Event();ready=queue.Queue()
    thread=threading.Thread(target=fixture,args=(stop,ready));thread.start()
    producer=None;errors=[];samples=[]
    try:
        hwnd,state=ready.get(timeout=10)
        assert gui.GetForegroundWindow()==hwnd,"foreground unavailable; no capture"
        times=[C.c_uint64() for _ in range(4)]
        assert C.windll.kernel32.GetProcessTimes(C.c_void_p(-1),*[C.byref(v) for v in times])
        action={"type":"desktop_visual_watch","request":{"window":{"handle":hwnd,"pid":os.getpid(),
            "name":"OpenDive disposable full-HD capture probe","class":"OpenDiveFullHDWatchFixture"},
            "process_created":times[0].value,"duration_ms":2000}}
        def produce():
            try:
                # Initial stable frame, then persistent independently known tiles.
                time.sleep(.12 if continuous else .30)
                start=time.perf_counter()
                critical=0
                while time.perf_counter()-start<(2.25 if continuous else 1.45) and len(samples)<400:
                    elapsed=time.perf_counter()-start
                    index=0
                    if critical<len(CRITICAL) and elapsed>=critical*.14+(.22 if continuous else 0):
                        critical+=1;index=critical
                    count=gui.SendMessage(hwnd,UPDATE,index,0)
                    assert count==len(samples)+1
                    assert d.DwmFlush()==0
                    samples.append(time.perf_counter())
            except BaseException as e:errors.append(repr(e))
        with subprocess.Popen([str(exe),"desktop-session","--execute","--trusted-desktop-session"],
                stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.PIPE,text=True,encoding="utf-8") as p:
            try:
                def read():
                    line=p.stdout.readline()
                    if not line:raise RuntimeError("capture session closed")
                    return json.loads(line)
                assert read()["ready"]
                p.stdin.write(json.dumps(action)+"\n");p.stdin.flush()
                reply=read()
                assert reply["approval_required"] and reply["action"]==action
                assert gui.GetForegroundWindow()==hwnd
                producer=threading.Thread(target=produce);producer.start()
                p.stdin.write("y\n");p.stdin.flush()
                result=read()
                assert result["ok"],result
                v=result["observation"]
                p.stdin.close();assert p.wait(timeout=10)==0
            except BaseException:
                p.kill();p.wait(timeout=5);raise
        producer.join(timeout=5)
        assert not producer.is_alive() and not errors,errors
        assert v["source"]["width"]==WIDTH and v["source"]["height"]==HEIGHT,v["source"]
        assert v["authorization"]=="observation_only" and v["input_dispatched"] is False
        assert v["raw_frame_files_retained"]==0 and v["qualification"] is False
        observed={(r["x"],r["y"]) for r in v["changed_regions"]}
        expected={CRITICAL[i] for i in state["critical"]}
        missed=sorted(expected-observed)
        producer_fps=(len(samples)-1)/(samples[-1]-samples[0]) if len(samples)>1 else 0
        result={"qualification":False,"capture_window":"synthetic self-owned 1920x1080","producer_mode":"continuous" if continuous else "burst",
            "producer_updates":len(samples),"producer_fps":producer_fps,
            "frames":v["frames"],"capture_fps":v["consumed_fps"],"delta_p95_us":v["delta_p95_us"],
            "readback_p95_us":v["readback_p95_us"],"critical_tiles_planned":len(CRITICAL),
            "critical_tiles_produced":len(expected),"critical_tiles_missed":missed,
            "raw_frame_files_retained":0,"capture_duration_us":v["duration_us"],
            "all_transient_changes_observed":False}
        print("G4_FULLHD_DEVELOPMENT",json.dumps(result),flush=True)
        assert len(expected)==len(CRITICAL) and not missed,"critical tile evidence incomplete"
    finally:
        if producer:producer.join(timeout=5)
        stop.set();thread.join(timeout=5)
        assert not thread.is_alive(),"fixture cleanup failed"

if __name__=="__main__":
    if not __debug__ or os.environ.get("OPENDIVE_PHYSICAL_VALIDATION")!="1":
        raise SystemExit("explicit physical validation required")
    run(pathlib.Path(sys.argv[1]).resolve(),continuous="--continuous" in sys.argv[2:])
