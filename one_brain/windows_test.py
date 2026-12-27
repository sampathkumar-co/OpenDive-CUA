"""Stage 2 fixtures. Only newly opened test windows receive input."""
from hands import (api, gui, C, guard, wait, Stop, read_controls, press, type_text)
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time
import win32process

HERE = Path(__file__).resolve().parent
PAGE = """<!doctype html><title>Orchard fixture</title>
<style>body{font:24px Segoe UI;margin:5%}button,input,select{font:inherit;margin:12px}</style>
<h1>Orchard</h1><label>Search fruit<input type=search></label>
<p><label>Fruit<select size=3><option>Apple<option>Kiwi<option>Orange</select></label>
<p>Spring <button onclick="this.textContent='Spring selected'">Choose</button>
<p>Summer <button onclick="this.textContent='Summer selected'">Choose</button>
<p><label><input type=checkbox>Include seeds</label>"""


def visible():
    windows = set()
    def add(h, _):
        flag = C.c_int()
        if gui.IsWindowVisible(h) and not C.windll.dwmapi.DwmGetWindowAttribute(h,14,C.byref(flag),4) and not flag.value:
            windows.add(h)
    gui.EnumWindows(add,None)
    return windows


def pid(h):
    return win32process.GetWindowThreadProcessId(h)[1]


def belongs(h, profile):
    import win32com.client
    records=win32com.client.GetObject("winmgmts:").ExecQuery(
        f"SELECT CommandLine FROM Win32_Process WHERE ProcessId={pid(h)}")
    return any(str(profile).lower() in (r.CommandLine or "").lower() for r in records)


def launch(app, root, page=None):
    before = visible()
    if app in ("Settings","Paint"):
        if any(gui.GetWindowText(h) == app or gui.GetWindowText(h).endswith(" - "+app) for h in before):
            raise Stop("already open")
        if app == "Settings":
            os.startfile("ms-settings:display")
        else:
            os.startfile("mspaint.exe")
        proc = None
    else:
        profile = root / "profile"
        profile.mkdir()
        args = ["--user-data-dir="+str(profile)]
        if app == "Code":
            exe = Path(os.environ["LOCALAPPDATA"]) / "Programs/Microsoft VS Code/Code.exe"
            (profile/"User").mkdir()
            (profile/"User/settings.json").write_text(json.dumps({
                "update.mode":"none","extensions.autoUpdate":False,
                "workbench.startupEditor":"none","telemetry.telemetryLevel":"off",
                "editor.accessibilitySupport":"on","workbench.tips.enabled":False,
                "chat.disableAIFeatures":True
            }))
            path = root / "orchard.txt"
            path.write_text("Apple and orange\nPear and apple\n")
            args += ["--force-renderer-accessibility","--disable-extensions","--new-window",str(path)]
        else:
            exe = Path(r"C:\Program Files\Google\Chrome\Application\chrome.exe" if app == "Chrome"
                       else r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe")
            path = root / "orchard.html"
            path.write_text(PAGE)
            args += ["--no-first-run","--no-default-browser-check","--disable-sync",
                     "--force-renderer-accessibility","--disable-background-networking",page or path.as_uri()]
        proc = subprocess.Popen([str(exe), *args], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    until = time.monotonic()+20
    while time.monotonic()<until:
        wait(.2)
        for h in visible()-before:
            title = gui.GetWindowText(h)
            if proc and (("Orchard fixture" in title or "orchard.txt" in title) or
                         (page and gui.GetClassName(h)=="Chrome_WidgetWin_1" and title)) and (proc.pid==pid(h) or belongs(h,profile)):
                return h
            if app=="Settings" and title=="Settings" and gui.GetClassName(h)=="ApplicationFrameWindow":
                return h
            if app=="Paint" and title=="Untitled - Paint":
                return h
    else:
        raise Stop("test window unavailable")


def focus(h):
    from hands import uia
    guard()
    gui.ShowWindow(h,3)
    if gui.GetForegroundWindow()!=h:
        try:
            uia.ElementFromHandle(h).SetFocus()
        except Exception:
            pass
        wait(.3)
    if gui.GetForegroundWindow()!=h:
        gui.ShowWindow(h,6)
        gui.ShowWindow(h,9)
        wait(.3)
    if gui.GetForegroundWindow()!=h:
        gui.SetWindowPos(h,-1,0,0,0,0,3)
        gui.SetWindowPos(h,-2,0,0,0,0,3)
        wait(.3)
    guard(h)


def keys(h,*codes):
    guard(h)
    try:
        for k in codes:
            guard(h)
            api.keybd_event(k,0,0,0)
    finally:
        for k in reversed(codes):
            api.keybd_event(k,0,2,0)
    wait(.55,h)


def run(app, test):
    root = Path(tempfile.mkdtemp(prefix="orchard-"))
    h = launch(app,root)
    owner = pid(h)
    try:
        focus(h)
        wait(2,h)
        test(h,app)
    finally:
        if gui.IsWindow(h) and pid(h)==owner:
            guard()
            gui.PostMessage(h,0x10,0,0)
            wait(.7)


def check_window(h, app):
    def case(name, role, mode, goal, index=0):
        def matching(items):
            return sorted([c for c in items if c.name==name and c.role==role],key=lambda c:c.center[::-1])

        def confirmed(items):
            if mode=="rename":
                return any(c.name==goal and c.role==role for c in items)
            targets=matching(items)
            if len(targets)<=index:
                return False
            target=targets[index]
            if mode=="select":
                return bool(target.state("SelectionItem","IsSelected"))
            if mode=="text":
                return target.state("Value","Value")==goal
            return target.state("Toggle","ToggleState")==goal

        row=dict(app=app,control=name,index=index,goal=goal,passed=False)
        guard(h)
        try:
            before=read_controls(h)
            options=matching(before)
            c=options[index]
            row.update(matches=len(options),center=c.center)
            if confirmed(before):
                raise ValueError("already set")
            if mode=="text":
                row["action"]=type_text(h,c,goal)
            else:
                row["action"]=press(h,c,before,confirmed,idempotent=mode=="select")
            for _ in range(4):
                wait(.25,h)
                if confirmed(read_controls(h)):
                    row["passed"]=True
                    break
        except Stop:
            raise
        except Exception as e:
            row["error"]=type(e).__name__
        print(row,flush=True)
        with (HERE/"stage2.jsonl").open("a",encoding="utf8") as out:
            print(json.dumps(row),file=out)
    if app in ("Edge","Chrome"):
        case("Search fruit","edit","text","orange")
        case("Kiwi","option","select","selected")
        case("Choose","button","rename","Summer selected",1)
        case("Include seeds","check box","toggle",1)
    if app=="Code":
        wait(2,h)
        keys(h,17,72)
        case("Find","edit","text","apple")
        case("Replace","edit","text","berry")
        case("Match Case (Alt+C)","check box","toggle",1)
        case("Match Whole Word (Alt+W)","check box","toggle",1)
    if app=="Paint":
        for name in ("Pencil","Oval","Eraser","Rectangle"):
            case(name,"button","toggle",1)
    if app=="Settings":
        for name in ("Apps","Time & language","Accessibility","System"):
            case(name,"list item","select","selected")
            wait(.5,h)


if __name__=="__main__":
    for name in sys.argv[1:]:
        run(name,check_window)
