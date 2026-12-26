"""Test windows only. No full-desktop capture, clipboard or shell commands."""
import base64
import io
import os
from pathlib import Path
import re
import tempfile

import hands
from hands import (C, api, gui, uia, guard, wait, Stop, read_controls, Control,
                   click_point, press, signature)
import win32ui
from PIL import Image
from windows_test import focus, launch, pid, keys

PRIVATE = re.compile(r"(?i)\b(?:bank(?:ing)?|passwords?|passcode|pin code|one.time code|credit card|cvv)\b")
DAMAGE = re.compile(r"(?i)\b(pay|purchase|buy|subscribe|send|share|post|publish|permanently delete|delete forever|install|uninstall|disable protection|turn off protection)\b")
APPS = ("Code","Chrome","Edge","Paint")


def capture(h):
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
        stream=io.BytesIO()
        im.save(stream,format="PNG")
        return base64.b64encode(stream.getvalue()).decode(),w,b
    finally:
        dest.SelectObject(old)
        gui.DeleteObject(bmp.GetHandle())
        dest.DeleteDC()
        src.DeleteDC()
        gui.ReleaseDC(h,dc)


def inspect(h):
    guard(h)
    controls=read_controls(h,private=True)
    if not controls:
        raise Stop("window unavailable")
    for c in controls:
        if PRIVATE.search(c.name) or os.environ["USERNAME"].casefold() in c.name.casefold():
            raise Stop("private window")
    guard(h)
    return controls


def key_codes(combo):
    special={"ctrl":17,"control":17,"shift":16,"alt":18,"enter":13,"return":13,
             "tab":9,"escape":27,"esc":27,"up":38,"down":40,"left":37,"right":39,
             "backspace":8,"space":32,"home":36,"end":35,"pageup":33,"pagedown":34,
             ",":188,"comma":188,".":190,"/":191,"-":189,"=":187,"[":219,"]":221}
    parts=combo.lower().replace(" ","").split("+")
    codes=[special.get(p,ord(p.upper()) if len(p)==1 and p.isascii() and p.isalnum() else 0) for p in parts]
    if (0 in codes or len(codes)>4 or any(k not in (16,17,18) for k in codes[:-1])
            or (17 in codes and codes[-1] in map(ord,"VXCOWNTQJP")) or (18 in codes and codes[-1]==9)):
        raise Stop("shortcut outside test window scope")
    return codes


def type_literal(h,text):
    if PRIVATE.search(text) or len(text)>500 or not text.isprintable():
        raise Stop("unsafe text")
    for ch in text:
        guard(h)
        e=uia.GetFocusedElement()
        if not e or e.CurrentIsPassword or PRIVATE.search(e.CurrentName or ""):
            raise Stop("private field")
        # Always send literal Unicode, including braces and modifier characters.
        hands.send_keys("{"+ch+"}" if ch in "{}+^%~()" else ch,pause=0,with_spaces=True)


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

    def snapshot(self):
        h=self.h
        self.controls=inspect(h)
        self.origin=gui.ClientToScreen(h,(0,0))
        x,y=self.origin
        positions=[]
        for i,c in enumerate(self.controls):
            if not c.name and c.role in ("pane","group","custom","image"):
                continue
            l,t,r,b=c.box
            positions.append([i,c.role,c.name[:120],l-x,t-y,r-x,b-y])
        png,self.width,self.height=capture(h)
        guard(h)
        self.frame+=1
        return {"frame":self.frame,"size":[self.width,self.height],"controls":positions},png

    def act(self,name,args):
        h=self.h
        guard(h)
        if pid(h)!=self.owned[h]:
            raise Stop("lost window")
        now=inspect(h)
        if signature(self.controls)!=signature(now) or self.origin!=gui.ClientToScreen(h,(0,0)):
            return "screen changed, no action"
        if name=="read_controls":
            return "refreshed"
        if name=="find_on_screen":
            return [i for i,c in enumerate(now) if args["text"].casefold() in c.name.casefold()]
        if name=="open_app":
            self.open(args["app"])
            return "opened"
        if name=="click_name":
            i=int(args["id"])
            if not 0<=i<len(now) or not now[i].name:
                return "no such named control"
            c=now[i]
        elif name=="click_point":
            x=self.origin[0]+round(float(args["x"])*self.width/1000)
            y=self.origin[1]+round(float(args["y"])*self.height/1000)
            if not (0<=x-self.origin[0]<self.width and 0<=y-self.origin[1]<self.height):
                return "outside picture"
            e=uia.ElementFromPoint(hands.types.tagPOINT(x,y))
            if not any(uia.CompareElements(e,item.element) for item in now):
                return "no matching element"
            c=Control(e,e.CurrentName or "",e.CurrentLocalizedControlType,(x,y,x+1,y+1),tuple(e.GetRuntimeId()))
        else:
            c=None
        target=c.name if c else str(args)
        if name=="press_keys":
            target+=" "+(uia.GetFocusedElement().CurrentName or "")
        if DAMAGE.search(target):
            self.questions+=1
            if not self.approve(target):
                raise Stop("approval required")
            guard(h)
            if signature(now)!=signature(inspect(h)):
                return "changed during approval, no action"
        if name=="click_point":
            click_point(h,c)
        elif name=="click_name":
            selected=c.state("SelectionItem","IsSelected")
            def selected_now(items):
                return any(v.rid==c.rid and v.state("SelectionItem","IsSelected") for v in items)
            return press(h,c,now,selected_now,idempotent=selected==0)
        elif name=="press_keys":
            keys(h,*key_codes(args["keys"]))
        elif name=="type_text":
            type_literal(h,args["text"])
        elif name=="scroll":
            lines=int(args["lines"])
            keys(h,34 if lines>0 else 33)
        else:
            return "unknown tool, no action"
        return "input sent"
