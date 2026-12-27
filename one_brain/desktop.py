"""Test windows only. No full-desktop capture, clipboard or shell commands."""
import base64
import io
from pathlib import Path
import re
import tempfile
from comtypes import COMError

import hands
from hands import (C, api, gui, uia, guard, wait, Stop, read_controls, Control,
                   click_point, press)
import win32ui
from PIL import Image
from windows_test import focus, launch, pid, keys

PRIVATE = re.compile(r"(?i)\b(?:\w*bank(?:ing)?|passwords?|passwordmanager|passcode|pin code|one.time code)\b")
DAMAGE = re.compile(r"(?i)\b(?:pay|purchase|buy|order|send|post|publish|install|"
                    r"permanently\s+delete|delete\s+permanently|delete\s+forever|permanent\s+delete|"
                    r"turn\s+off\s+(?:[\w-]+\s+)*(?:protection|firewall|security|antivirus)|"
                    r"disable\s+(?:[\w-]+\s+)*(?:protection|firewall|security|antivirus))\b")
PROTECTION = re.compile(r"(?i)\b(protection|firewall|antivirus|safe browsing|safebrowsing|smart\s*screen|security)\b")
APPS = ("Code","Chrome","Edge","Paint")

def needs_approval(name,role):
    return bool(role in ("button","menu item","app bar button","check box","radio button","switch") and DAMAGE.search(name or ""))


def capture(h, pad=False):
    # PrintWindow reads only the owned client even if something overlaps it.
    guard(h)
    _,_,w,b=gui.GetClientRect(h)
    dc=gui.GetDC(h)
    src=win32ui.CreateDCFromHandle(dc)
    dest=src.CreateCompatibleDC()
    bmp=win32ui.CreateBitmap()
    bmp.CreateCompatibleBitmap(src,w,b)
    old=dest.SelectObject(bmp)
    try:
        if not C.windll.user32.PrintWindow(h,dest.GetSafeHdc(),3):
            raise Stop("no picture")
        im=Image.frombuffer("RGB",(w,b),bmp.GetBitmapBits(True),"raw","BGRX",0,1)
        if all(a==z for a,z in im.getextrema()):
            raise Stop("blank picture")
        if pad and (w,b)!=(1920,1020):
            # Give even a small popup the same tested frame geometry.
            canvas=Image.new("RGB",(1920,1020),"#34363a")
            box=viewport(w,b)
            canvas.paste(im.resize((box[2],box[3]),Image.Resampling.LANCZOS),box[:2])
            im=canvas
        stream=io.BytesIO()
        im.save(stream,format="PNG")
        return base64.b64encode(stream.getvalue()).decode(),w,b
    finally:
        dest.SelectObject(old)
        gui.DeleteObject(bmp.GetHandle())
        dest.DeleteDC()
        src.DeleteDC()
        gui.ReleaseDC(h,dc)


def viewport(w,h):
    scale=min(1920/w,1020/h)
    width,height=round(w*scale),round(h*scale)
    return ((1920-width)//2,(1020-height)//2,width,height)


def inspect(h):
    guard(h)
    controls=read_controls(h,private=True)
    if not controls:
        raise Stop("window unavailable")
    if PRIVATE.search(gui.GetWindowText(h)):
        raise Stop("private window")
    for c in controls:
        if c.role in ("window", "document", "dialog") and PRIVATE.search(c.name):
            raise Stop("private window")
        if c.role=="edit" and "address" in c.name.lower() and PRIVATE.search(c.state("Value","Value") or ""):
            raise Stop("private window")
    guard(h)
    return controls


def key_codes(combo):
    special={"ctrl":17,"control":17,"shift":16,"alt":18,"enter":13,"return":13,
             "tab":9,"escape":27,"esc":27,"up":38,"down":40,"left":37,"right":39,
             "delete":46,"del":46,"backspace":8,"space":32,"home":36,"end":35,"pageup":33,"pagedown":34,
             ",":188,"comma":188,".":190,"/":191,"-":189,"=":187,"[":219,"]":221}
    special.update({f"f{i}":111+i for i in range(1,25)})
    parts=combo.lower().replace(" ","").split("+")
    codes=[special.get(p,ord(p.upper()) if len(p)==1 and p.isascii() and p.isalnum() else 0) for p in parts]
    if 0 in codes:
        raise ValueError("unknown key")
    return codes


def type_literal(h,text):
    if len(text)>500 or not text.isprintable():
        raise Stop("unsafe text")
    for ch in text:
        guard(h)
        e=uia.GetFocusedElement()
        if not e or e.CurrentIsPassword or PRIVATE.search(e.CurrentName or ""):
            raise Stop("private field")
        # Always send literal Unicode, including braces and modifier characters.
        hands.send_keys("{"+ch+"}" if ch in "{}+^%~()" else ch,pause=0,with_spaces=True)


def shortcuts(combo):
    # A single chord may itself contain spaces around its plus signs.
    combo=re.sub(r"\s*\+\s*", "+", combo.strip().lower())
    chunks=re.split(r"(?:,?\s+(?:then\s+)?|,(?=[a-z]))",combo)
    if not 1<=len(chunks)<=2:
        raise ValueError("expected one or two shortcuts")
    return [key_codes(k) for k in chunks]


def drag(h, start, end, shift):
    guard(h)
    for p in (start,end):
        if gui.GetAncestor(gui.WindowFromPoint(p),2)!=h:
            raise ValueError("drag endpoint is covered")
    api.SetCursorPos(start)
    hands.mouse=start
    wait(.09,h)
    if shift:
        api.keybd_event(16,0,0,0)
    try:
        api.mouse_event(2,0,0,0,0)
        try:
            for i in range(1,31):
                guard(h)
                p=tuple(round(a+(b-a)*i/30) for a,b in zip(start,end))
                api.SetCursorPos(p)
                hands.mouse=p
                wait(.013,h)
        finally:
            api.mouse_event(4,0,0,0,0)
    finally:
        if shift:
            api.keybd_event(16,0,2,0)


class Desktop:
    def __init__(self, approve=lambda target: False):
        self.owned={}
        self.approve=approve
        self.questions=0
        self.frame=0
        self.h=None

    def open(self, app, root=None, page="about:blank"):
        if app not in APPS:
            raise Stop("outside test profiles")
        root=root or Path(tempfile.mkdtemp(prefix="orchard-"))
        self.h=launch(app,root,page)
        self.owned[self.h]=pid(self.h)
        focus(self.h)
        wait(2,self.h)

    def close(self):
        for h,owner in self.owned.items():
            if gui.IsWindow(h) and pid(h)==owner:
                gui.PostMessage(h,0x10,0,0)

    def sync(self):
        guard()
        h=gui.GetForegroundWindow()
        root=gui.GetAncestor(h,3) if h else 0  # GA_ROOTOWNER
        if not any(a in self.owned and pid(a)==self.owned[a] for a in (h,root)):
            raise Stop("focus outside test windows")
        self.h=h
        return h

    def box(self,c):
        l,t,r,b=c.box
        x,y=self.origin
        dx,dy,w,h=viewport(self.width,self.height)
        def unit(v,scale):
            return max(0,min(1000,round(1000*v/scale)))
        return [unit(dx+(l-x)*w/self.width,1920),unit(dy+(t-y)*h/self.height,1020),
                unit(dx+(r-x)*w/self.width,1920),unit(dy+(b-y)*h/self.height,1020)]

    def point(self,x,y):
        dx,dy,w,h=viewport(self.width,self.height)
        a,b=float(x)*1.92-dx,float(y)*1.02-dy
        if not (0<=a<=w and 0<=b<=h):
            raise ValueError("point outside window")
        return (self.origin[0]+min(self.width-1,round(a*self.width/w)),
                self.origin[1]+min(self.height-1,round(b*self.height/h)))

    def snapshot(self):
        h=self.sync()
        self.source=h
        self.controls=inspect(h)
        self.origin=gui.ClientToScreen(h,(0,0))
        self.focus=self.focused()
        png,self.width,self.height=capture(h,pad=True)
        positions=[]
        values=[]
        for i,c in enumerate(self.controls):
            if not c.name and c.role in ("pane","group","custom","image"):
                continue
            positions.append([i,c.role,c.name[:120],*self.box(c)])
            value=c.state("Value","Value")
            toggle=c.state("Toggle","ToggleState")
            selected=c.state("SelectionItem","IsSelected")
            if value is not None or toggle is not None or selected is not None:
                values.append({"id":i,"value":str(value)[:300] if value is not None else None,
                               "toggle":toggle,"selected":selected})
        guard(h)
        self.frame+=1
        return {"frame":self.frame,"controls":positions,"values":values},png

    def focused(self):
        e=uia.GetFocusedElement()
        return tuple(e.GetRuntimeId()) if e else None

    def describe(self,c):
        if c is None:
            return None
        return dict(id=c.rid,name=c.name,role=c.role,box=self.box(c))

    def resolve(self,old,now):
        current=next((n for n in now if n.rid==old.rid),None)
        self.details.update(expected=self.describe(old),actual=self.describe(current))
        if not current or (current.name,current.role)!=(old.name,old.role):
            raise ValueError("target gone or different")
        return current

    def retry_stale(self,h,old):
        now=inspect(h)
        matches=[c for c in now if c.name==old.name and c.role==old.role and c.box==old.box]
        self.details["stale_matches"]=len(matches)
        if len(matches)!=1:
            raise ValueError("stale target has no single name, type and place match")
        return matches[0]

    def at_point(self,p,now):
        x,y=p
        def hit(items):
            return next((c for c in reversed(items)
                         if c.box[0]<=x<c.box[2] and c.box[1]<=y<c.box[3]),None)
        old=hit(self.controls)
        new=hit(now)
        self.details.setdefault("points",[]).append(dict(expected=self.describe(old),actual=self.describe(new)))
        if not old or not new or (old.rid,old.name,old.role)!=(new.rid,new.name,new.role):
            raise ValueError("point target gone or different")
        if gui.GetAncestor(gui.WindowFromPoint(p),2)!=self.h:
            raise ValueError("target covered")
        e=uia.ElementFromPoint(hands.types.tagPOINT(*p))
        if not e or e.CurrentIsPassword:
            raise ValueError("missing or private target")
        return Control(e,e.CurrentName or "",e.CurrentLocalizedControlType,(x,y,x+1,y+1),tuple(e.GetRuntimeId()))

    def act(self,name,args):
        self.details={"window":self.source,"frame":self.frame}
        h=self.sync()
        if name=="read_controls":
            return "refreshed"
        if name=="open_app":
            self.open(args["app"])
            return "opened"
        if h!=self.source:
            self.details["current_window"]=h
            raise ValueError("target window changed")
        now=inspect(h)
        if name=="find_on_screen":
            return [i for i,c in enumerate(now) if args["text"].casefold() in c.name.casefold()]
        c=None
        if name=="click_name":
            i=int(args["id"])
            if not 0<=i<len(self.controls):
                raise ValueError("no control with this id")
            c=self.resolve(self.controls[i],now)
        elif name in ("click_point","drag"):
            if gui.ClientToScreen(h,(0,0))!=self.origin:
                raise ValueError("target coordinate system moved")
            start=self.point(args["x"],args["y"])
            c=self.at_point(start,now)
            if name=="drag":
                end=self.point(args["end_x"],args["end_y"])
                self.at_point(end,now)
        chords=shortcuts(args["keys"]) if name=="press_keys" else []
        # A window shortcut still has the same target when an unrelated field gains focus.
        if name=="type_text" or (chords and len(chords[0])==1):
            actual=self.focused()
            self.details.update(expected_focus=self.focus,actual_focus=actual)
            if self.focus!=actual:
                raise ValueError("focused target changed")
        target=c.name if c else ""
        self.details["acted_target"]=self.describe(c)
        if name=="press_keys":
            if chords[-1][-1] in (13,32):
                target=uia.GetFocusedElement().CurrentName or ""
            if [16,46] in chords:
                target="Delete forever"
        protected_switch=False
        if c and PROTECTION.search(c.name):
            protected_switch=(c.state("Toggle","ToggleState")==1 or
                              c.state("SelectionItem","IsSelected") is True)
        if name=="press_keys" and chords and chords[-1][-1] in (13,32):
            focused=uia.GetFocusedElement()
            if focused and PROTECTION.search(focused.CurrentName or ""):
                from pywinauto.uia_defines import get_elem_interface
                try:
                    protected_switch=get_elem_interface(focused,"Toggle").CurrentToggleState==1
                except Exception:
                    pass
        role=c.role if c else ""
        focused=uia.GetFocusedElement() if name=="press_keys" else None
        focused_name=(focused.CurrentName or "") if focused else ""
        focus_is_search=bool(re.search(r"(?i)\b(search|find|address)\b",focused_name))
        keyboard_submit=bool(name=="press_keys" and chords and chords[-1][-1]==13 and not focus_is_search and any(
            needs_approval(v.name,v.role) and re.search(r"(?i)\b(send|post|pay|order)\b",v.name)
            for v in now))
        if needs_approval(target,role) or keyboard_submit or protected_switch:
            self.questions+=1
            if not self.approve(target):
                raise Stop("approval required")
            guard(h)
            if c:
                self.resolve(c,inspect(h))
            elif self.focused()!=self.focus:
                raise ValueError("focus changed during approval")
        try:
            if name=="click_point":
                click_point(h,c)
            elif name=="drag":
                drag(h,start,end,args.get("shift",False))
            elif name=="click_name":
                selected=c.state("SelectionItem","IsSelected")
                def selected_now(items):
                    return any(v.rid==c.rid and v.state("SelectionItem","IsSelected") for v in items)
                try:
                    return press(h,c,now,selected_now,idempotent=selected==0)
                except COMError as exc:
                    c=self.retry_stale(h,c)
                    if not c.element.CurrentIsEnabled:
                        raise ValueError("control is disabled; no click")
                    click_point(h,c)
                    return "mouse after COM error"
            elif name=="press_keys":
                for chord in chords:
                    keys(h,*chord)
            elif name=="type_text":
                type_literal(h,args["text"])
            elif name=="scroll":
                keys(h,34 if int(args["lines"])>0 else 33)
            else:
                raise ValueError("unknown tool")
        except Stop as exc:
            if str(exc)!="focus changed" or self.sync()==h:
                raise
            return "test popup opened or closed"
        return "input sent"
