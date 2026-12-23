"""Physical opt-in. Standalone disposable Win32 controls and a loopback HTML page."""
import ctypes, http.server, json, os, pathlib, queue, subprocess, sys, threading
import win32gui as gui, win32con as wc, win32event

# This harness answers approvals itself. Plain piped input is refused by default.
os.environ.setdefault("OPENDIVE_SUPERVISED_STDIN", "1")

HTML=b"""<title>Local test</title><input type="text" id="draft"><input id="reset" type="checkbox"
 onchange="document.getElementById('state').textContent='ready'">
<input id="swap" type="checkbox" onchange="let n=document.getElementById('draft');n.replaceWith(n.cloneNode())"><div id="state">ready</div>
<div draggable="true" id="source">item</div>
<div id="dest" ondragover="event.preventDefault()"
 ondrop="event.preventDefault(); document.getElementById('state').textContent='moved'">drop</div>"""

class Page(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        self.send_response(200)
        self.send_header("Content-Type","text/html")
        self.end_headers()
        body=HTML
        if self.path=="/slow":
            body+=b"<script>state.textContent='pending';setTimeout(()=>state.textContent='ready',700)</script>"
        if self.path in ("/route-browser","/route-ambiguous"):
            body+=b"""<input type="checkbox" id="route_preview" aria-label="Enable preview" onchange="state.textContent=this.checked?'checked':'ready'">"""
        if self.path=="/route-ambiguous":
            body+=b'<input type="checkbox" id="duplicate_preview" aria-label="Enable preview">'
        if self.path=="/route-unsupported":
            body+=b'<div role="checkbox" aria-label="Enable preview" aria-checked="false" tabindex="0">Custom checkbox</div>'
        self.wfile.write(body)
    def log_message(self,*args):pass

def window(stop,ready):
    ctypes.windll.comctl32.InitCommonControls()
    cls=gui.WNDCLASS()
    cls.lpszClassName="OpenDiveDisposableControls"
    cls.lpfnWndProc=gui.DefWindowProc
    cls.hbrBackground=wc.COLOR_WINDOW+1
    cls.hInstance=gui.GetModuleHandle(None)
    gui.RegisterClass(cls)
    owner=gui.CreateWindow(cls.lpszClassName,"Disposable owner",wc.WS_OVERLAPPEDWINDOW,
                           100,100,280,180,0,0,cls.hInstance,None)
    gui.ShowWindow(owner,wc.SW_SHOWNOACTIVATE)
    hwnd=gui.CreateWindowEx(wc.WS_EX_APPWINDOW,cls.lpszClassName,"Local batch test",wc.WS_OVERLAPPEDWINDOW,
                          140,140,520,340,owner,0,cls.hInstance,None)
    lf=gui.LOGFONT()
    lf.lfFaceName="Segoe UI"
    lf.lfHeight=-30
    font=gui.CreateFontIndirect(lf)
    try:
        def child(klass,text,style,y,num):
            h=gui.CreateWindow(klass,text,wc.WS_CHILD|wc.WS_VISIBLE|style,30,y,430,54,hwnd,num,cls.hInstance,None)
            gui.SendMessage(h,wc.WM_SETFONT,font,1)
            return h
        check=child("Button","Enable preview",wc.BS_AUTOCHECKBOX,20,101)
        edit=child("Edit","start",wc.WS_BORDER,95,102)
        slider=child("msctls_trackbar32","",0,170,103)
        gui.ShowWindow(hwnd,wc.SW_SHOW)
        gui.UpdateWindow(hwnd)
        ready.put((hwnd,check,edit,slider))
        while not stop.is_set():
            win32event.MsgWaitForMultipleObjects((),False,50,wc.QS_ALLINPUT)
            gui.PumpWaitingMessages()
    finally:
        gui.DestroyWindow(hwnd)
        gui.DestroyWindow(owner)
        gui.DeleteObject(font)
        gui.UnregisterClass(cls.lpszClassName,cls.hInstance)

def run(origin,steps,deny_stale=False,change_after_probe=None,route_refusal=None,final_checks=None,expect_final_failure=False):
    cmd=[str(pathlib.Path(sys.argv[1]).resolve()),"browser","--execute","--trusted-local-browser",
         "--session","--trusted-desktop-batch","--session-permissions","--origin",origin,"--python",sys.executable]
    with subprocess.Popen(cmd,stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.PIPE,text=True) as p:
        def send(s):
            p.stdin.write(s+"\n")
            p.stdin.flush()
        events=[]
        for line in p.stdout:
            e=json.loads(line)
            print(json.dumps(e),flush=True)
            events.append(e)
            if change_after_probe and e.get("batch_step")==3 and e.get("step_verified"):
                assert e["matched"] is True
                change_after_probe()
            if e.get("ready"):send(json.dumps({"steps":steps,"final_checks":final_checks or []}))
            if e.get("approval_required"):
                # Only this static, self-owned fixture may answer automatically.
                a=e["action"]
                if "popup_owner" in a:
                    assert a["popup_owner"]["pid"]==os.getpid() and "session_option" not in e
                    a=a["operation"]
                assert a["type"] in {"navigate","probe_text","drag_transition","finish","check","uncheck","fill","inspect_route",
                    "desktop_uia_search","desktop_uia_transition","desktop_uia_set_value","desktop_visual_ground"}
                if a["type"]=="inspect_route":assert a["ids"]==["role:checkbox:Enable preview"] and a["capability"]=="check"
                if a["type"].startswith("desktop"):
                    obj=a.get("target") or a["request"].get("root",a["request"])
                    assert obj.get("root",obj.get("window"))["pid"]==os.getpid()
                send("session" if "session_option" in e else "y")
        rc=p.wait(timeout=5)
        err=p.stderr.read()
        if expect_final_failure:
            assert rc!=0 and "declared final outcome not established" in err,err
            assert not any(e.get("batch_done") for e in events)
            assert sum(e.get("final_check") is not None for e in events)==1
            assert any(e.get("final_check") and e.get("verified") is False for e in events)
        elif route_refusal:
            assert rc!=0 and route_refusal in err,err
            assert not any(e.get("batch_done") or "auto_route" in e for e in events)
            assert not any(e.get("approval_required") and e.get("action",{}).get("type") in ("check","desktop_uia_transition") for e in events)
        elif change_after_probe:
            assert rc!=0 and "no fresh matching route" in err,err
            assert any(e.get("changed") for e in events)
            assert not any("auto_route" in e or e.get("batch_done") for e in events)
            print("Contradicted readiness blocked before route selection")
        elif deny_stale:
            assert rc!=0 and "stale session control" in err and not any(e.get("batch_done") for e in events),err
            assert not any(e.get("batch_step")==6 for e in events)
            print("Stale replacement blocked, no later action")
        else:
            assert rc==0 and events[-1]["batch_done"],err
        return events

def check_single_goal(origin,controls):
    hwnd,check,edit,slider=controls
    times=[ctypes.c_uint64() for _ in range(4)]
    assert ctypes.windll.kernel32.GetProcessTimes(ctypes.c_void_p(-1),*[ctypes.byref(v) for v in times])
    scope=dict(window=dict(handle=hwnd,pid=os.getpid(),name=gui.GetWindowText(hwnd),
                           **{"class":gui.GetClassName(hwnd)}),process_created=times[0].value,
               path=[],parent_runtime=[],offset=0,limit=16)
    def web(t,**kw):return dict(kind="browser",action=dict(type=t,**kw))
    start=web("navigate",url=origin+"/",expected_title="Local test")
    finish=web("finish")
    # The same logical checkbox goal, without a caller-authored native or
    # browser action. Confirm independent state on each offered surface.
    def route_page(path):return dict(start,action=dict(start["action"],url=origin+path))
    resolved=dict(kind="resolve",target=dict(label="Enable preview",
        desired=dict(kind="toggle",value=True),desktop=scope,browser=True))
    assert gui.SendMessage(check,wc.BM_GETCHECK)==0
    events=run(origin,[route_page("/route-browser"),resolved,
        web("probe_text",id="dom_id:state",expected="checked"),finish])
    assert any(e.get("compiled_from_single_goal") and e.get("auto_route")=="G3" for e in events)
    assert any(e.get("batch_step")==3 and e.get("matched") is True for e in events)
    assert gui.SendMessage(check,wc.BM_GETCHECK)==0
    events=run(origin,[start,resolved,finish])
    assert any(e.get("compiled_from_single_goal") and e.get("auto_route")=="native_first" for e in events)
    assert any(e.get("route")=="G2" for e in events) and gui.SendMessage(check,wc.BM_GETCHECK)==1
    gui.SendMessage(check,wc.BM_SETCHECK,0)
    run(origin,[route_page("/route-ambiguous"),resolved,finish],
        route_refusal="ambiguous browser route target or witness")
    assert gui.SendMessage(check,wc.BM_GETCHECK)==0
    events=run(origin,[route_page("/route-unsupported"),resolved,finish])
    assert any(e.get("route_capability_status")=="unsupported" for e in events)
    assert any(e.get("route")=="G2" for e in events) and gui.SendMessage(check,wc.BM_GETCHECK)==1
    gui.SendMessage(check,wc.BM_SETCHECK,0)
    print("G7_SINGLE_GOAL_PHYSICAL_RESULT",json.dumps({"verified":4,"planned":4,"qualification":False}),flush=True)

def check_final_outcomes(origin,controls):
    hwnd,check,edit,slider=controls
    def web(t,**kw):return dict(kind="browser",action=dict(type=t,**kw))
    start=web("navigate",url=origin+"/route-browser",expected_title="Local test")
    probe=web("probe_text",id="dom_id:state",expected="checked")
    change=web("check",id="dom_id:route_preview")
    reset=web("check",id="dom_id:reset")
    finish=web("finish")
    contract=[dict(probe=2,equals=True)]
    events=run(origin,[start,probe,change,finish],final_checks=contract)
    assert any(e.get("batch_step")==2 and e.get("matched") is False for e in events)
    assert any(e.get("final_check")==2 and e.get("matched") is True for e in events)
    assert events[-1]["declared_postconditions_verified"] is True
    assert events[-1]["final_checks_verified"]==1
    events=run(origin,[start,probe,change,reset,finish],final_checks=contract,expect_final_failure=True)
    # Both writes occurred exactly once; the contradictory final state
    # stops execution instead of retrying the earlier checkbox action.
    assert sum(e.get("step_verified") is True and e.get("batch_step") in (3,4) for e in events)==2
    assert not any(e.get("approval_required") and e.get("action",{}).get("type")=="finish" for e in events)
    print("G7_FINAL_OUTCOME_PHYSICAL_RESULT",json.dumps({"verified":2,"planned":2,"qualification":False}),flush=True)

def check_all(origin,controls):
    hwnd,check,edit,slider=controls
    times=[ctypes.c_uint64() for _ in range(4)]
    assert ctypes.windll.kernel32.GetProcessTimes(ctypes.c_void_p(-1),*[ctypes.byref(v) for v in times])
    scope=dict(window=dict(handle=hwnd,pid=os.getpid(),name=gui.GetWindowText(hwnd),
                           **{"class":gui.GetClassName(hwnd)}),process_created=times[0].value,
               path=[],parent_runtime=[],offset=0,limit=16)
    def goal(num,cap,kind,value,**kw):
        return dict(kind="desktop",goal=dict(scope=scope,query=dict(capability=cap,automation_id=str(num)),
                    desired=dict(kind=kind,value=value)),**kw)
    def web(t,**kw):return dict(kind="browser",action=dict(type=t,**kw))
    start=web("navigate",url=origin+"/",expected_title="Local test")
    probe=web("probe_text",id="dom_id:state",expected="ready")
    drag=web("drag_transition",id="dom_id:source",destination="dom_id:dest",verify_id="dom_id:state",
             before="ready",expected="moved")
    finish=web("finish")
    yes=dict(probe=2,equals=True)
    no=dict(probe=2,equals=False)
    events=run(origin,[start,probe,dict(drag,when=yes),goal(102,"set_value","text","skip",when=no),
                       goal(102,"set_value","text","draft",when=yes),goal(101,"toggle","toggle",True),
                       goal(101,"toggle","toggle",False),finish])
    assert gui.GetWindowText(edit)=="draft" and gui.SendMessage(check,wc.BM_GETCHECK)==0
    assert events[-1]["skipped"]==1
    assert any(e.get("permission_used",{}).get("permission")=="click_checkbox" for e in events)
    events=run(origin,[start,goal(103,"range_value","range",35),goal(103,"range_value","range",55),
                       goal(103,"range_value","range",35),finish])
    assert gui.SendMessage(slider,wc.WM_USER)==35
    assert any(e.get("permission_used",{}).get("permission")=="set_slider" for e in events)
    native_probe=dict(kind="desktop",goal=dict(scope=scope,query=dict(capability="read",automation_id="102"),
                      desired=dict(kind="probe_text",expected="first")))
    events=run(origin,[start,goal(102,"set_value","text","first"),goal(102,"set_value","text","second"),
                       goal(102,"set_value","text","first"),native_probe,dict(drag,when=dict(probe=5,equals=True)),finish])
    assert events[-1]["skipped"]==0
    assert gui.GetWindowText(edit)=="first"
    assert any(e.get("permission_used",{}).get("permission")=="type_exact" for e in events)
    # Verify a native checkbox condition and refresh it after a real transition.
    off=goal(101,"toggle","probe_toggle",False)
    off["goal"]["desired"]={"kind":"probe_toggle","expected":False}
    events=run(origin,[start,off,goal(101,"toggle","toggle",True,when=yes),
        dict(drag,when=dict(probe=2,equals=True,fresh=True)),
        goal(101,"toggle","toggle",False),finish])
    assert events[-1]["skipped"]==1 and any(e.get("changed") for e in events)
    assert gui.SendMessage(check,wc.BM_GETCHECK)==0
    print("Native state refresh prevented browser drag")
    reset=web("check",id="dom_id:reset")
    uncheck=web("uncheck",id="dom_id:reset")
    events=run(origin,[start,drag,reset,drag,uncheck,reset,finish])
    assert sum(e.get("permission_used",{}).get("permission")=="browser_control" for e in events)==2
    fill=web("fill",id="dom_id:draft",value="draft")
    change=web("fill",id="dom_id:draft",value="second")
    events=run(origin,[start,fill,change,fill,finish])
    assert any(e.get("permission_used",{}).get("permission")=="browser_control" for e in events)
    run(origin,[start,fill,change,web("check",id="dom_id:swap"),fill,finish],deny_stale=True)
    check_single_goal(origin,controls)
    # A true G2 probe and a false G3 probe permit only the desktop route.
    parent=gui.GetWindow(hwnd,wc.GW_OWNER)
    owner=dict(handle=parent,pid=os.getpid(),name=gui.GetWindowText(parent),
               **{"class":gui.GetClassName(parent)})
    hybrid=dict(kind="auto",desktop_ready=3,browser_ready=2,
                goal=goal(102,"set_value","text","local")["goal"],action=fill["action"] | {"value":"local"})
    absent=web("probe_text",id="dom_id:state",expected="absent")
    guarded=dict(reset,when=dict(probe=3,equals=True,fresh=True))
    run(origin,[start,absent,native_probe,guarded,hybrid,finish],
        change_after_probe=lambda:gui.SetWindowText(edit,"external"))
    assert gui.GetWindowText(edit)=="external"
    gui.SetWindowText(edit,"first")
    events=run(origin,[start,absent,dict(native_probe,owner=owner),hybrid,finish])
    assert gui.GetWindowText(edit)=="local" and any(e.get("auto_route")=="G2" for e in events)
    approvals=[e for e in events if e.get("batch_step")==4 and e.get("approval_required")]
    assert len(approvals)>=2 and all(e["action"].get("popup_owner")==owner and "session_option" not in e for e in approvals)
    print("Owner approval retained through automatic dispatch")
    events=run(origin,[start,probe,native_probe,hybrid,finish])
    assert gui.GetWindowText(edit)=="local" and any(e.get("auto_route")=="G3" for e in events)
    events=run(origin,[start,probe,drag,dict(reset,when=dict(probe=2,equals=True,fresh=True)),finish])
    assert events[-1]["skipped"]==1 and any(e.get("changed") for e in events)
    slow=dict(start,action=dict(start["action"],url=origin+"/slow"))
    events=run(origin,[slow,dict(probe,until=dict(equals=True,attempts=8,interval_ms=150)),finish])
    assert any(e.get("samples",0)>1 for e in events)
    events=run(origin,[start,goal(102,"set_value","text","popup",owner=owner),finish])
    assert gui.GetWindowText(edit)=="popup"
    print("Owned popup action verified")
    # Resolve an actual Win32 edit selector from the live broker.
    cmd=[sys.argv[1],"desktop-session","--execute","--trusted-desktop-session"]
    def edit_action(action,ok=True):
        proc=subprocess.run(cmd,input=json.dumps(action)+"\ny\n",capture_output=True,text=True,timeout=25)
        assert (proc.returncode==0)==ok,proc.stderr
        return json.loads(proc.stdout.splitlines()[-1])
    obs=edit_action(dict(type="desktop_edit_controls",window=scope["window"]))
    control,=obs["observation"]["controls"]
    assert control["target"]["handle"]==edit and control["value"]=="popup"
    before=control["selection"]
    for op,after in [(dict(kind="range",start=1,end=3),[1,3]),(dict(kind="select_all"),[0,5]),
                     (dict(kind="home"),[0,0]),(dict(kind="end"),[5,5]),
                     (dict(kind="extend_to_start"),[0,5]),(dict(kind="home"),[0,0]),
                     (dict(kind="select_word"),[0,5]),(dict(kind="home"),[0,0]),
                     (dict(kind="extend_to_end"),[0,5])]:
        action=dict(type="desktop_edit_selection",target=control["target"],expected="popup",before=before,selection=op)
        assert edit_action(action)["observation"]["selection"]==after
        assert gui.SendMessage(edit,0x00b0)==(after[0]|(after[1]<<16)) and gui.GetWindowText(edit)=="popup"
        before=after
    edit_action(dict(action,before=[1,1]),False)
    print("Edit selection operations and stale denial verified")
    # Use only the normal OS focus request for the window we created.
    if gui.GetForegroundWindow()!=hwnd:
        gui.SetForegroundWindow(hwnd)
    assert gui.GetForegroundWindow()==hwnd,"test window did not receive foreground"
    events=run(origin,[start,probe,goal(101,"toggle","toggle",True,phrase="Enable preview",require_visual=True,when=yes),finish])
    assert gui.SendMessage(check,wc.BM_GETCHECK)==1
    assert any(e.get("route")=="G2+G4" for e in events)
    check_final_outcomes(origin,controls)
    print("All physical batch checks passed")

if __name__=="__main__":
    if not __debug__ or os.environ.get("OPENDIVE_PHYSICAL_VALIDATION")!="1":
        raise SystemExit("requires explicit Windows validation opt-in and assertions")
    stop=threading.Event()
    ready=queue.Queue()
    t=threading.Thread(target=window,args=(stop,ready))
    with http.server.ThreadingHTTPServer(("127.0.0.1",0),Page) as server:
        web=threading.Thread(target=server.serve_forever)
        web.start()
        t.start()
        try:
            check=check_single_goal if "--single-goal" in sys.argv[2:] else check_final_outcomes if "--final-outcomes" in sys.argv[2:] else check_all
            check(f"http://127.0.0.1:{server.server_port}",ready.get(timeout=5))
        finally:
            stop.set()
            t.join()
            server.shutdown()
            web.join()
