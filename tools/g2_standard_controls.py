"""Physical development control probe. No input outside this process."""
import json, os, pathlib, queue, sys, threading, time, uuid, hashlib
if not __debug__ or os.environ.get("OPENDIVE_PHYSICAL_VALIDATION") != "1":
    raise SystemExit("physical development opt-in and assertions required")
sys.path.insert(0,str(pathlib.Path("research/g2-holdout-v1").resolve()))
from replay_session import Session
import win32gui as g, win32con as c
title="Disposable-"+uuid.uuid4().hex
ready=queue.Queue()
stop=threading.Event()
events=[]

def canvas():
    inst=g.GetModuleHandle(None)
    cls=g.WNDCLASS()
    cls.hInstance=inst
    cls.lpszClassName=title
    def proc(h,msg,w,l):
        if msg==c.WM_APP+3:
            g.DestroyWindow(chk)
            return ctrl(3,"Check",c.BS_AUTOCHECKBOX|c.WS_GROUP)
        if msg==c.WM_COMMAND and l:
            events.append((w&65535,w>>16,l))
        return g.DefWindowProc(h,msg,w,l)
    cls.lpfnWndProc=proc
    g.RegisterClass(cls)
    h=g.CreateWindowEx(0,title,title,c.WS_OVERLAPPEDWINDOW,40,60,460,360,0,0,inst,None)
    try:
        def ctrl(i,name,style,kind="Button"):
            return g.CreateWindowEx(0,kind,name,c.WS_CHILD|c.WS_VISIBLE|style,10,i*42,280,150 if kind=="ComboBox" else 32,h,100+i,inst,None)
        a=ctrl(1,"First",c.BS_AUTORADIOBUTTON|c.WS_GROUP)
        b=ctrl(2,"Second",c.BS_AUTORADIOBUTTON)
        chk=ctrl(3,"Check",c.BS_AUTOCHECKBOX|c.WS_GROUP)
        combo=ctrl(4,"",c.CBS_DROPDOWNLIST|c.WS_GROUP,"ComboBox")
        g.SendMessage(a,c.BM_SETCHECK,1,0)
        g.SendMessage(combo,c.CB_ADDSTRING,0,"Alpha")
        g.SendMessage(combo,c.CB_ADDSTRING,0,"Beta")
        g.SendMessage(combo,c.CB_SETCURSEL,0,0)
        g.ShowWindow(h,c.SW_SHOWNOACTIVATE)
        ready.put((h,a,b,chk,combo))
        while not stop.is_set():
            g.PumpWaitingMessages()
            time.sleep(.001)
    finally:
        g.DestroyWindow(h)
        g.UnregisterClass(title,inst)

def run(binary,baseline=False):
    print(hashlib.sha256(pathlib.Path(binary).read_bytes()).hexdigest(),flush=True)
    h,a,b,chk,combo=ready.get(timeout=5)
    with Session(binary) as s:
        root,=[x for x in s.act(dict(type="desktop_inspect"))["windows"] if x["pid"]==os.getpid() and x["handle"]==h]
        assert root["name"]==title
        def check(ctrl):return g.SendMessage(ctrl,c.BM_GETCHECK,0,0)
        assert (check(a),check(b),check(chk))==(1,0,0)
        for role,ctrl,op,fields in [(50013,b,"select",{}),(50002,chk,"toggle",dict(expected=False,value=True)),(50003,combo,"expand",dict(expected=False,value=True))]:
            found=s.act(dict(type="desktop_uia_observe_role",window=root,role=role))["controls"]
            t,=[x["target"] for x in found if x["target"]["native_handle"]==ctrl]
            assert t["runtime"] and t["root"]==root and t["role"]==role
            result=s.act(dict(type="desktop_uia_"+op,target=t,**fields))
            assert result["verified"]
            if role==50013:assert (check(a),check(b))==(0,1)
            if role==50002:assert check(chk)==1
            if role==50003:assert g.SendMessage(combo,c.CB_GETDROPPEDSTATE,0,0)==1
            print(json.dumps(dict(role=role,dispatch_us=result["dispatch_us"],route=result.get("dispatch_route"),verified=True)),flush=True)
            if not baseline and role in (50013,50002):
                assert result["dispatch_route"]=="win32_auto_button"
                assert events.count((g.GetDlgCtrlID(ctrl),0,ctrl))==1
        if not baseline:
            scope=dict(window=root,process_created=t["process_created"],path=[],parent_runtime=[],offset=0,limit=16)
            for role,ctrl,pattern,old,value in [(50003,combo,"expand_collapse",True,False),
                                                (50002,chk,"toggle",True,False),
                                                (50013,a,"select_item",False,True)]:
                page=s.act(dict(type="desktop_uia_page",request=scope))
                node,=[n for n in page["nodes"] if n.get("target") and n["target"].get("native_handle")==ctrl]
                assert node["role"]==role and node["patterns"][pattern] is old
                action=dict(type="desktop_uia_transition",target=node["target"],change=dict(pattern=pattern,expected=old,value=value))
                result=s.act(action)
                assert result["verified"] and result["post_target"]["runtime"]==node["target"]["runtime"]
                assert result["dispatch_route"]==("win32_combo" if role==50003 else "win32_auto_button")
                if role==50003:assert not g.SendMessage(combo,c.CB_GETDROPPEDSTATE,0,0)
                if role==50002:assert check(chk)==0
                if role==50013:assert (check(a),check(b))==(1,0)
                print(json.dumps(dict(structured=role,dispatch_us=result["dispatch_us"],route=result["dispatch_route"],verified=True)),flush=True)
        if not baseline:
            # Recreate the proposed target under the same label. A new HWND
            # must not inherit permission even with identical style and ID.
            with Session(binary) as fresh:
                old,=[x["target"] for x in fresh.act(dict(type="desktop_uia_observe_role",window=root,role=50002))["controls"] if x["target"].get("native_handle")==chk]
                replacement=g.SendMessage(h,c.WM_APP+3,0,0)
                assert replacement and replacement!=chk and not g.IsWindow(chk)
                assert check(replacement)==0
                count=len(events)
                try:fresh.act(dict(type="desktop_uia_toggle",target=old,expected=False,value=True))
                except RuntimeError as e:
                    assert "stale" in str(e) and check(replacement)==0 and len(events)==count
                    print(json.dumps(dict(replaced_refusal=True)))
                else:raise AssertionError("unexpected replaced control toggle")
                chk=replacement
        # Reusing the stale precondition must not trigger another notification.
        count=len(events);old=not baseline
        try:s.act(dict(type="desktop_uia_toggle",target=next(x["target"] for x in s.act(dict(type="desktop_uia_observe_role",window=root,role=50002))["controls"] if x["target"]["native_handle"]==chk),expected=old,value=not old))
        except RuntimeError as e:
            assert "precondition" in str(e) and check(chk)==int(baseline) and len(events)==count
            print(json.dumps(dict(stale_refusal=True)))
        else:raise AssertionError("unexpected stale toggle")
if __name__=="__main__":
    thread=threading.Thread(target=canvas)
    thread.start()
    try:run(sys.argv[1],"--baseline" in sys.argv)
    finally:stop.set();thread.join(timeout=4)
