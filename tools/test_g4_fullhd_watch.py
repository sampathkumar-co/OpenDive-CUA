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

# This harness answers approvals itself. Plain piped input is refused by default.
os.environ.setdefault("OPENDIVE_SUPERVISED_STDIN", "1")

WIDTH,HEIGHT=1920,1080
TILE=32
UPDATE=wc.WM_APP+71
CRITICAL=[(64+i*64,128) for i in range(8)]
# Each pulse has a distinct tile. A complete observation requires both edges.
PULSES=[(64+(i%8)*64,224+(i//8)*64,1<<(i%4)) for i in range(32)]
u=C.WinDLL("user32",use_last_error=True)
d=C.WinDLL("dwmapi")
u.SetThreadDpiAwarenessContext.argtypes=[C.c_void_p]
u.SetThreadDpiAwarenessContext.restype=C.c_void_p
d.DwmGetWindowAttribute.argtypes=[W.HWND,W.DWORD,C.c_void_p,W.DWORD]
d.DwmFlush.restype=C.c_long

class Timing(C.Structure):
    # Packed DWM_TIMING_INFO from dwmapi.h. Global compositor timing only.
    _pack_=1
    _fields_=[("size",W.DWORD),("refresh_rate",C.c_uint64),("period",C.c_uint64),
              ("compose_rate",C.c_uint64),("vblank",C.c_uint64),("refresh",C.c_uint64),
              ("dx_refresh",W.DWORD),("compose",C.c_uint64),("frame",C.c_uint64),
              ("rest",C.c_byte*228)]
def timing():
    t=Timing();t.size=C.sizeof(t)
    if d.DwmGetCompositionTimingInfo(None,C.byref(t))!=0:return None
    return (t.refresh,t.frame)
u.NotifyWinEvent.argtypes=[W.DWORD,W.HWND,W.LONG,W.LONG]

def fixture(stop,ready,flush_gdi=False,check_events=False):
    gdi=C.WinDLL("gdi32")
    previous=u.SetThreadDpiAwarenessContext(C.c_void_p(-4))
    assert previous,"PMv2 DPI unavailable"
    cls=gui.WNDCLASS()
    cls.hInstance=gui.GetModuleHandle(None)
    cls.lpszClassName="OpenDiveFullHDWatchFixture"
    cls.hbrBackground=wc.COLOR_WINDOW+1
    state={"updates":0,"critical":[],"pulse":0,"edges":[0]*len(PULSES)}
    dark=gui.CreateSolidBrush(0)
    light=gui.CreateSolidBrush(0xffffff)
    def paint(hwnd):
        dc,ps=gui.BeginPaint(hwnd)
        try:
            gui.FillRect(dc,(0,0,WIDTH,HEIGHT),light)
            if state["updates"]%2:
                gui.FillRect(dc,(32,32,64,64),dark)
            if state["pulse"]:
                x,y,_=PULSES[state["pulse"]-1]
                gui.FillRect(dc,(x,y,x+TILE,y+TILE),dark)
            for i in state["critical"]:
                x,y=CRITICAL[i]
                gui.FillRect(dc,(x,y,x+TILE,y+TILE),dark)
        finally:gui.EndPaint(hwnd,ps)
    def proc(hwnd,msg,w,l):
        if msg==wc.WM_PAINT:
            paint(hwnd);return 0
        if msg==UPDATE:
            edge=l!=state["pulse"]
            state["updates"]+=1
            if l!=state["pulse"]:
                for pulse in (state["pulse"],l):
                    if pulse:state["edges"][pulse-1]+=1
                state["pulse"]=l
            if 1<=w<=len(CRITICAL) and w-1 not in state["critical"]:
                state["critical"].append(w-1)
            gui.InvalidateRect(hwnd,None,False);gui.UpdateWindow(hwnd)
            if flush_gdi and not gdi.GdiFlush():
                return 0
            if check_events and edge and l==1:
                # Child value change should arrive. A process-matched but
                # unrelated top-level window must never contribute a record.
                u.NotifyWinEvent(0x800e,state["child"],-4,0)
                u.NotifyWinEvent(0x800c,state["other"],-4,0)
            if edge:
                # An accessibility-aware producer can supplement WGC. This
                # notification never proves the pixels were presented.
                u.NotifyWinEvent(0x800a,hwnd,-4,0)
            return state["updates"]
        return gui.DefWindowProc(hwnd,msg,w,l)
    cls.lpfnWndProc=proc
    gui.RegisterClass(cls)
    hwnd=gui.CreateWindowEx(wc.WS_EX_APPWINDOW,cls.lpszClassName,"OpenDive disposable full-HD capture probe",
        wc.WS_POPUP|wc.WS_CLIPCHILDREN,0,0,WIDTH,HEIGHT,0,0,cls.hInstance,None)
    try:
        if check_events:
            state["child"]=gui.CreateWindow("Static","",wc.WS_CHILD,0,0,1,1,hwnd,0,cls.hInstance,None)
            state["other"]=gui.CreateWindow("Static","",wc.WS_POPUP,0,0,1,1,0,0,cls.hInstance,None)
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
        if "other" in state:
            gui.DestroyWindow(state["other"])
        gui.DestroyWindow(hwnd);gui.UnregisterClass(cls.lpszClassName,cls.hInstance)
        gui.DeleteObject(dark);gui.DeleteObject(light)
        u.SetThreadDpiAwarenessContext(previous)

def run(exe,continuous=False,sustained=False,flush_gdi=False,check_events=False):
    continuous=continuous or sustained
    duration=10000 if sustained else 2000
    stop=threading.Event();ready=queue.Queue()
    thread=threading.Thread(target=fixture,args=(stop,ready,flush_gdi,check_events));thread.start()
    producer=None;errors=[];samples=[];critical_start=[];edges=[[] for _ in PULSES]
    try:
        hwnd,state=ready.get(timeout=10)
        deadline=time.monotonic()+45
        while gui.GetForegroundWindow()!=hwnd and time.monotonic()<deadline:
            time.sleep(.05)
        assert gui.GetForegroundWindow()==hwnd,"foreground unavailable; no capture"
        times=[C.c_uint64() for _ in range(4)]
        assert C.windll.kernel32.GetProcessTimes(C.c_void_p(-1),*[C.byref(v) for v in times])
        action={"type":"desktop_visual_watch","request":{"window":{"handle":hwnd,"pid":os.getpid(),
            "name":"OpenDive disposable full-HD capture probe","class":"OpenDiveFullHDWatchFixture"},
            "process_created":times[0].value,"duration_ms":duration,**({"state_events":True} if sustained else {})}}
        def produce():
            try:
                # Initial stable frame, then persistent independently known tiles.
                time.sleep(.12 if continuous else .30)
                start=time.perf_counter()
                critical=0
                next_pulse=0
                remaining=0
                old=0
                while (not stop.is_set() and time.perf_counter()-start<
                       (duration/1000+.25 if continuous else 1.45) and len(samples)<duration):
                    elapsed=time.perf_counter()-start
                    index=0
                    if critical<len(CRITICAL) and elapsed>=critical*.14+(.22 if continuous else 0):
                        critical+=1;index=critical
                    if (sustained and not remaining and next_pulse<len(PULSES)
                            and elapsed>=.75+next_pulse*.25):
                        remaining=PULSES[next_pulse][2]
                        next_pulse+=1
                    pulse=next_pulse if remaining else 0
                    if index:critical_start.append(time.perf_counter_ns())
                    count=gui.SendMessage(hwnd,UPDATE,index,pulse)
                    if old!=pulse:
                        tick=time.perf_counter_ns()//100
                        refresh=timing()
                        for k in (old,pulse):
                            if k:edges[k-1].append((tick,refresh))
                        old=pulse
                    if remaining:remaining-=1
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
            "producer_gdi_flush":flush_gdi,"producer_updates":len(samples),"producer_fps":producer_fps,
            "frames":v["frames"],"capture_fps":v["consumed_fps"],"delta_p95_us":v["delta_p95_us"],
            "readback_p95_us":v["readback_p95_us"],"critical_tiles_planned":len(CRITICAL),
            "critical_tiles_produced":len(expected),"critical_tiles_missed":missed,
            "raw_frame_files_retained":0,"capture_duration_us":v["duration_us"],
            "all_transient_changes_observed":False}
        # Windows perf_counter and WGC SystemRelativeTime use the QPC epoch.
        # A negative number warns the producer started changing the tile before
        # WGC supplied its first sample. Still report all misses against the oracle.
        if "first_sample_100ns" in v:
            result["critical_start_from_baseline_us"]=[
                (start-v["first_sample_100ns"]*100)//1000 for start in critical_start]
        result["setup_us"]=v["setup_us"];result["capture_interval_100ns"]=v.get("capture_interval_100ns")
        if sustained:
            result.update({k:v[k] for k in (
                "sample_gap_p95_us","sample_gap_max_us","sample_gaps_over_60hz_period",
                "duplicate_timestamps","worker_cpu_us","worker_lifetime_peak_working_set_bytes",
                "changed_transitions")})
            counts={(r["x"],r["y"]):n for r,n in zip(
                v["changed_regions"],v["region_transition_counts"],strict=True)}
            result["pulse_trials"]=[
                {"tile":[x,y],"producer_periods":periods,
                 "produced_edges":state["edges"][i],"observed_edges":counts.get((x,y),0)}
                for i,(x,y,periods) in enumerate(PULSES)]
            result["incomplete_pulses"]=sum(
                not (p["produced_edges"]==p["observed_edges"]==2)
                for p in result["pulse_trials"])
            stamps=v["sample_stamps_100ns"]
            assert len(stamps)==v["frames"] and all(a<=b for a,b in zip(stamps,stamps[1:]))
            result.update({k:v[k] for k in ("queued_pairs","frame_callbacks","state_event_hints","delivery_age_p95_us")})
            result["state_notifications_produced"]=sum(state["edges"])
            result["presentation_proven"]=False
            for event,interval in zip(result["pulse_trials"],edges,strict=True):
                if len(interval)!=2:continue
                (a,ta),(b,tb)=interval
                event.update(duration_us=(b-a)//10,wgc_timestamps_in_producer_interval=sum(a<=stamp<b for stamp in stamps),
                             global_refresh_delta=tb[0]-ta[0] if ta and tb else None,
                             global_composition_delta=tb[1]-ta[1] if ta and tb else None)
            if "tile_edges_sample_x_y" in v:
                assert sum(a==b for a,b in zip(stamps,stamps[1:]))==v["duplicate_timestamps"]
                result.update({k:v[k] for k in ("tile_edges_truncated","unique_sample_times","state_refresh_required")})
                if v["state_event_hints"]:
                    assert v["state_refresh_required"] and v["suggested_perception_region"]==dict(x=0,y=0,width=WIDTH,height=HEIGHT)
                if not v["tile_edges_truncated"]:
                    from collections import Counter
                    trace=v["tile_edges_sample_x_y"]
                    assert all(0<i<len(stamps) for i,x,y in trace)
                    assert Counter((x,y) for _,x,y in trace)==counts
                    for event,interval in zip(result["pulse_trials"],edges,strict=True):
                        if len(interval)==2:
                            event["edge_offsets_from_start_us"]=[(stamps[i]-interval[0][0])//10 for i,x,y in trace if [x,y]==event["tile"]]
            result["heartbeat_transitions"]=counts.get((32,32),0)
            if check_events:
                from collections import Counter
                observed_events=Counter(row["win_event"] for row in v["window_events"])
                receipts=[row["receipt_100ns"] for row in v["window_events"]]
                result["event_oracle"]={"kinds":dict(observed_events),"journal_count":v["window_event_count"],
                    "truncated":v["window_event_journal_truncated"],"visual_proof":v["state_events_prove_presentation"]}
                assert not v["window_event_journal_truncated"] and receipts==sorted(receipts) and all(receipts)
                assert observed_events[0x800e]==1 and observed_events[0x800c]==0,result["event_oracle"]
                assert observed_events[0x800a]==sum(state["edges"]),result["event_oracle"]
                assert v["state_refresh_required"] and not v["state_events_prove_presentation"]
        print("G4_FULLHD_DEVELOPMENT",json.dumps(result),flush=True)
        assert len(expected)==len(CRITICAL) and not missed,"critical tile evidence incomplete"
        if sustained:
            assert state["edges"]==[2]*len(PULSES),"incomplete pulse production"
            assert not result["incomplete_pulses"],"not every pulse observed on both edges"
    finally:
        stop.set()
        if producer:producer.join(timeout=5)
        thread.join(timeout=5)
        assert not thread.is_alive(),"fixture cleanup failed"

if __name__=="__main__":
    if not __debug__ or os.environ.get("OPENDIVE_PHYSICAL_VALIDATION")!="1":
        raise SystemExit("explicit physical validation required")
    run(pathlib.Path(sys.argv[1]).resolve(),continuous="--continuous" in sys.argv[2:],sustained="--sustained" in sys.argv[2:],flush_gdi="--flush-gdi" in sys.argv[2:],check_events="--check-events" in sys.argv[2:])
