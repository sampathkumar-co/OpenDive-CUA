"""Physical development test of one logical goal across G3, G2 and G4.
Only disposable local browser and self-owned custom Win32 surfaces are approved.
No global input, external sites, paid model calls or frozen qualification.
"""
import ctypes as C
import http.server
import json
import os
import pathlib
import queue
import subprocess
import sys
import threading
import time
import win32gui as gui
import win32con as wc
import win32event

SOURCE=(70,65,300,135)
DEST=(490,65,720,135)
WITNESS=(70,280,420,350)
TEXT="draft 42"
MODES={"invoke":"Apply","scroll":"Browse","type":"Draft","drag":"Move"}
class Page(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        if self.path not in ("/","/browser"):
            self.send_error(404);return
        body=b'<title>Routing fixture</title><div id="status">Ready</div>'
        if self.path=="/browser":
            body+=b"""<button type="button" onclick="statusNode.textContent='Completed'">Apply</button><script>const statusNode=document.getElementById('status')</script>"""
        self.send_response(200)
        self.send_header("Content-Type","text/html")
        self.end_headers()
        self.wfile.write(body)
    def log_message(self,*args):pass

RESET=wc.WM_APP+50

def custom_window(stop, ready):
    state={"mode":"invoke","writes":0,"done":False,"typed":"","wheel":0,"moves":0,"pressed":False}
    instance=gui.GetModuleHandle(None)
    cls=gui.WNDCLASS()
    cls.hInstance=instance
    cls.lpszClassName="OpenDiveRoutingCanvas"
    cls.hbrBackground=wc.COLOR_WINDOW+1
    fontdef=gui.LOGFONT()
    fontdef.lfFaceName="Arial"
    fontdef.lfHeight=-38
    font=gui.CreateFontIndirect(fontdef)
    def inside(point,rect):
        return rect[0]<=point[0]<rect[2] and rect[1]<=point[1]<rect[3]
    def point(lp):return (C.c_short(lp&65535).value,C.c_short((lp>>16)&65535).value)
    def paint(hwnd):
        mode=state["mode"]
        dc,ps=gui.BeginPaint(hwnd)
        try:
            old=gui.SelectObject(dc,font)
            try:
                gui.SetTextColor(dc,0)
                gui.SetBkMode(dc,wc.TRANSPARENT)
                gui.Rectangle(dc,*SOURCE)
                gui.DrawText(dc,MODES[mode],-1,(SOURCE[0]+10,SOURCE[1]+10,SOURCE[2],SOURCE[3]),wc.DT_LEFT|wc.DT_SINGLELINE|wc.DT_VCENTER)
                if mode=="drag":
                    gui.Rectangle(dc,*DEST)
                    gui.DrawText(dc,"Drop",-1,(DEST[0]+10,DEST[1]+10,DEST[2],DEST[3]),wc.DT_LEFT|wc.DT_SINGLELINE|wc.DT_VCENTER)
                if state["done"]:
                    gui.DrawText(dc,"Completed",-1,WITNESS,wc.DT_LEFT|wc.DT_SINGLELINE|wc.DT_VCENTER)
            finally:gui.SelectObject(dc,old)
        finally:gui.EndPaint(hwnd,ps)
    def redraw(hwnd):
        gui.InvalidateRect(hwnd,None,True);gui.UpdateWindow(hwnd)
    def proc(hwnd,msg,w,l):
        if msg==RESET:
            state.clear()
            state.update(mode=list(MODES)[w],writes=0,done=bool(l),typed="",wheel=0,moves=0,pressed=False,drag_start=None,drag_end=None)
            redraw(hwnd);return 1
        mode=state["mode"]
        if msg==wc.WM_PAINT:paint(hwnd);return 0
        if msg==wc.WM_ACTIVATE and (w&65535)!=0:
            gui.SetFocus(hwnd);return 0
        if msg==wc.WM_LBUTTONDOWN and mode=="drag":
            state["drag_start"]=point(l);state["pressed"]=inside(point(l),SOURCE);return 0
        if msg==wc.WM_MOUSEMOVE and mode=="drag":
            if state["pressed"] and (w&wc.MK_LBUTTON):state["moves"]+=1
            return 0
        if msg==wc.WM_CANCELMODE:state["pressed"]=False;return 0
        if msg==wc.WM_LBUTTONUP and mode in ("drag","invoke"):
            state["writes"]+=1
            if mode=="drag":state["drag_end"]=point(l)
            state["done"]=(inside(point(l),SOURCE) if mode=="invoke"
                else state["pressed"] and state["moves"]>0 and inside(point(l),DEST))
            state["pressed"]=False;redraw(hwnd);return 0
        if msg==wc.WM_MOUSEWHEEL and mode=="scroll":
            state["writes"]+=1;state["wheel"]+=C.c_short((w>>16)&65535).value
            state["done"]=state["wheel"]==-240 and inside(gui.ScreenToClient(hwnd,point(l)),SOURCE)
            redraw(hwnd);return 0
        if msg==wc.WM_CHAR and mode=="type":
            state["typed"]+=chr(w)
            if len(state["typed"])==len(TEXT):
                state["writes"]+=1;state["done"]=state["typed"]==TEXT
                redraw(hwnd)
            return 0
        return gui.DefWindowProc(hwnd,msg,w,l)
    cls.lpfnWndProc=proc
    gui.RegisterClass(cls)
    hwnd=gui.CreateWindowEx(wc.WS_EX_APPWINDOW,cls.lpszClassName,"OpenDive disposable visual routing",wc.WS_POPUP|wc.WS_CLIPCHILDREN,
                            40,40,980,620,0,0,instance,None)
    try:
        gui.ShowWindow(hwnd,wc.SW_SHOW)
        gui.UpdateWindow(hwnd)
        if gui.GetForegroundWindow()!=hwnd:
            try:gui.SetForegroundWindow(hwnd)
            except Exception:pass # Windows owns foreground arbitration.
        if gui.GetForegroundWindow()==hwnd:gui.SetFocus(hwnd)
        ready.put((hwnd,state))
        while not stop.is_set():
            win32event.MsgWaitForMultipleObjects((),False,50,wc.QS_ALLINPUT)
            gui.PumpWaitingMessages()
    finally:
        gui.DestroyWindow(hwnd);gui.DeleteObject(font);gui.UnregisterClass(cls.lpszClassName,instance)

def run_case(exe,origin,mode,case,hwnd,state):
    assert gui.SendMessage(hwnd,RESET,list(MODES).index(mode),int(case=="already"))==1
    if case!="browser":assert gui.GetForegroundWindow()==hwnd,"test canvas lacks foreground; no visual input"
    created=[C.c_uint64() for _ in range(4)]
    assert C.windll.kernel32.GetProcessTimes(C.c_void_p(-1),*[C.byref(v) for v in created])
    scope={"window":{"handle":hwnd,"pid":os.getpid(),"name":gui.GetWindowText(hwnd),"class":gui.GetClassName(hwnd)},
        "process_created":created[0].value,"path":[],"parent_runtime":[],"offset":0,"limit":16}
    desired={"kind":mode,"expected_name":"Completed"}
    if mode=="invoke":desired["witness_id"]="status"
    if mode=="drag":desired["destination"]="Drop"
    if mode=="scroll":desired["detents"]=-2
    if mode=="type":desired["text"]=TEXT
    target={"label":MODES[mode],"desired":desired,"desktop":scope,"browser":mode=="invoke","allow_visual":True}
    def web(kind,**fields):return {"kind":"browser","action":{"type":kind,**fields}}
    steps=[web("navigate",url=origin+("/browser" if case=="browser" else "/"),expected_title="Routing fixture"),
           {"kind":"resolve","target":target}]
    if case=="browser":steps.append(web("probe_text",id="dom_id:status",expected="Completed"))
    steps.append(web("finish"))
    expected_visual="desktop_visual_click" if mode=="invoke" else "desktop_visual_"+mode
    approved=[]
    events=[]
    geometry=[]
    cmd=[str(exe),"browser","--execute","--trusted-local-browser","--session","--trusted-desktop-batch",
         "--trusted-visual-batch","--origin",origin,"--python",sys.executable]
    with subprocess.Popen(cmd,stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.PIPE,text=True,encoding="utf-8") as p:
        def send(s):p.stdin.write(s+"\n");p.stdin.flush()
        try:
            for line in p.stdout:
                e=json.loads(line);events.append(e)
                if e.get("ready"):send(json.dumps({"steps":steps}))
                if e.get("approval_required"):
                    a=e["action"];kind=a["type"]
                    if kind=="navigate":assert a["url"] in (origin+"/",origin+"/browser")
                    elif kind=="inspect_route":assert a["ids"]==["role:button:Apply","dom_id:status"] and a["capability"]=="activate"
                    elif kind=="activate":assert a["id"]=="role:button:Apply" and a["verify_id"]=="dom_id:status" and a["expected"]=="Completed"
                    elif kind=="probe_text":assert a["id"]=="dom_id:status" and a["expected"]=="Completed"
                    elif kind=="finish":pass
                    elif kind=="desktop_uia_search":
                        assert mode=="invoke" and a["request"]["root"]==scope and a["request"]["query"]["name"]=="Apply"
                    elif kind=="desktop_visual_ground":
                        assert a["request"]["window"]==scope["window"] and a["request"]["process_created"]==scope["process_created"]
                        assert a["request"]["query"] in (MODES[mode],"Drop") and a["request"].get("region") is None
                    elif kind==expected_visual:
                        req=a["request"];surface=req if mode=="invoke" else req["surface"]
                        assert surface["window"]==scope["window"] and surface["process_created"]==scope["process_created"] and surface["witness"]=="Completed"
                        assert "session_option" not in e
                        assert gui.GetForegroundWindow()==hwnd
                        if mode=="type":assert req["text"]==TEXT
                        if mode=="scroll":assert req["detents"]==-2
                    else:raise AssertionError("unapproved action: "+kind)
                    if mode=="drag" and kind==expected_visual:
                        geometry.append({"source":surface["source"],"target":surface["target"],"destination":req["destination"]})
                    approved.append(kind)
                    send("y")
            rc=p.wait(timeout=5);err=p.stderr.read()
        except BaseException:
            p.kill();p.wait();raise
    if case=="already":
        assert rc!=0 and "witness already visible" in err,err
        assert state["writes"]==0 and not any(e.get("batch_done") for e in events)
    elif case=="browser":
        assert rc==0 and any(e.get("route")=="G3" and e.get("batch_step")==2 and e.get("step_verified") for e in events),err
        assert any(e.get("matched") is True for e in events) and state["writes"]==0
        assert expected_visual not in approved
    else:
        assert rc==0,{"error":err,"fixture_oracle":dict(state),"approved_geometry":geometry}
        assert state["writes"]==1 and state["done"],state
        assert any(e.get("route")=="G4" and e.get("batch_step")==2 and e.get("step_verified") for e in events)
        assert approved.count(expected_visual)==1
    row={"approved_geometry":geometry,"mode":mode,"case":case,"verified":True,"oracle":dict(state),"approved":approved,
         "timing":[e.get("last_sample") for e in events if e.get("batch_step")==2 and e.get("step_verified")]}
    return row

if __name__=="__main__":
    if not __debug__ or os.environ.get("OPENDIVE_PHYSICAL_VALIDATION")!="1":
        raise SystemExit("requires explicit physical validation opt-in")
    if "--unicode" in sys.argv:TEXT="café 中文"
    if "--aware" in sys.argv:assert C.windll.user32.SetProcessDpiAwarenessContext(C.c_void_p(-4))
    exe=pathlib.Path(sys.argv[1]).resolve()
    cases=[("invoke","visual"),("invoke","already"),("invoke","browser")]
    if "--invoke-only" not in sys.argv[2:]:cases += [(m,"visual") for m in ("drag","scroll","type")]
    if "--drag-only" in sys.argv[2:]:cases=[("drag","visual")]
    rows=[]
    with http.server.ThreadingHTTPServer(("127.0.0.1",0),Page) as server:
        web=threading.Thread(target=server.serve_forever);web.start()
        stop=threading.Event();ready=queue.Queue()
        thread=threading.Thread(target=custom_window,args=(stop,ready));thread.start()
        try:
            hwnd,state=ready.get(timeout=10)
            deadline=time.monotonic()+45
            while gui.GetForegroundWindow()!=hwnd and time.monotonic()<deadline:
                time.sleep(.05)
            if "--move-resize" in sys.argv:
                gui.MoveWindow(hwnd,-12,72,1000,640,True)
                time.sleep(.25)
            print("DISPLAY",json.dumps({"dpi":C.windll.user32.GetDpiForWindow(hwnd),
                  "rect":gui.GetWindowRect(hwnd),"monitors":C.windll.user32.GetSystemMetrics(80)}))
            for mode,case in cases:
                try:row=run_case(exe,f"http://127.0.0.1:{server.server_port}",mode,case,hwnd,state)
                except Exception as e:row={"mode":mode,"case":case,"verified":False,"error":repr(e)}
                rows.append(row);print("G7_VISUAL_ROUTE_PHYSICAL_TRIAL",json.dumps(row),flush=True)
        finally:
            stop.set();thread.join(timeout=5)
            server.shutdown();web.join()
            assert not thread.is_alive(),"fixture cleanup failed"
    print("G7_VISUAL_ROUTE_PHYSICAL_RESULT",json.dumps({"planned":len(rows),"verified":sum(r["verified"] for r in rows),"qualification":False}),flush=True)
    assert all(r["verified"] for r in rows)
