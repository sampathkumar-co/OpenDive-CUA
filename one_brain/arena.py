"""Prewritten checks for the ten public Arena cases on a normal laptop."""
import base64
import datetime
import io
import json
from pathlib import Path
import re
import subprocess
import sys
import tempfile
from urllib.parse import urlsplit, parse_qs

from agent import Desktop, run_task, wait, guard, Stop
from desktop import capture, inspect
from windows_test import keys, pid, gui, belongs
from hands import read_controls
from PIL import Image

HERE=Path(__file__).resolve().parent
CASES=json.loads((HERE/"ten.json").read_text())
LOG=HERE/"stage5.jsonl"
PAGES={2:"https://www.drugs.com/",3:"https://jalammar.github.io/illustrated-transformer/",
       5:"https://www.flightaware.com/",8:"https://www.lonelyplanet.com/",
       9:"https://www.qatarairways.com/en-hk/homepage.html"}
SITES=("lonelyplanet","airbnb","tripadvisor")
OUTPUT=HERE.parents[2]/"work"/"arena"
OUTPUT.mkdir(parents=True,exist_ok=True)


def tabs(h):
    # Count actual tab items only. The tab strip itself has the role "tab".
    return [c.name.lower() for c in read_controls(h) if c.role=="tab item" and c.center[1]<70]


def address(h):
    for c in read_controls(h):
        if c.role=="edit" and "address" in c.name.lower():
            value=c.state("Value","Value") or ""
            return urlsplit(value if "://" in value else "https://"+value)
    return urlsplit("")


def setup_tabs(d,root):
    # Only this run's empty profile. The test driver establishes the closed tab.
    h=d.h
    assert belongs(h,root/"profile")
    for url in ("https://www.airbnb.com/","https://www.tripadvisor.com/"):
        guard(h)
        count=len(tabs(h))
        subprocess.Popen([r"C:\Program Files\Google\Chrome\Application\chrome.exe",
                          "--user-data-dir="+str(root/"profile"),url],
                         stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
        for _ in range(40):
            wait(.25,h)
            if len(tabs(h))==count+1 and urlsplit(url).hostname.replace("www.","") in address(h).netloc:
                break
        else:
            raise Stop("could not set up travel tabs")
        wait(1,h)
    if "tripadvisor." not in address(h).netloc:
        raise Stop("wrong test tab")
    keys(h,17,87)
    if len(tabs(h))!=2:
        raise Stop("tab did not close")


def circle(h):
    # The red shape has to be on the canvas, below the ribbon and above the status bar.
    import cv2
    import numpy as np
    raw,w,b=capture(h)
    im=Image.open(io.BytesIO(base64.b64decode(raw)))
    a=np.asarray(im)[int(b*.25):b-80,80:w-80]
    red=((a[:,:,0]>170)&(a[:,:,1]<95)&(a[:,:,2]<95)).astype("uint8")
    contours,_=cv2.findContours(red,cv2.RETR_EXTERNAL,cv2.CHAIN_APPROX_SIMPLE)
    for cnt in contours:
        _,_,cw,ch=cv2.boundingRect(cnt)
        if min(cw,ch)>=24 and .90<=cw/ch<=1.11 and 4*3.14159*cv2.contourArea(cnt)/cv2.arcLength(cnt,True)**2>.82:
            return True
    return False


def current(n,h,date):
    if n==10:
        return circle(h)
    if n==8:
        labels=["".join(t.split()) for t in tabs(h)]
        return len(labels)==3 and all(any(site in l for l in labels) for site in SITES) and "tripadvisor." in address(h).netloc
    url=address(h)
    if n==2:
        return url.hostname in ("www.drugs.com","drugs.com") and (url.path.endswith("/tamiflu-side-effects.html")
            or (url.path.endswith("/tamiflu.html") and url.fragment=="side-effects"))
    if n==5:
        return url.hostname=="discussions.flightaware.com" and url.path.rstrip("/")=="/t/the-banter-thread/4412"
    if n==9:
        query=parse_qs(url.query)
        monday=date+datetime.timedelta(days=7-date.weekday())
        return all(query.get(k)==[v] for k,v in {"fromStation":"BOM","toStation":"STO","departing":monday.isoformat()}.items())
    return False


def read_json(p,default):
    if not p.is_file():
        return default
    text=p.read_text(encoding="utf-8-sig")
    try:
        return json.loads(text)
    except ValueError:
        text=re.sub(r"(?m)^\s*//[^\n]*","",text)
        return json.loads(re.sub(r",\s*([}\]])",r"\1",text))


def saved(n,root):
    profile=root/"profile"
    if n==3:
        bm=read_json(profile/"Default/Bookmarks",{})
        items=bm.get("roots",{}).get("bookmark_bar",{}).get("children",[])
        return any(item.get("url","").rstrip("/")==PAGES[3].rstrip("/") for item in items)
    if n==6:
        prefs=read_json(profile/"Default/Preferences",{})
        return prefs.get("homepage","").lower().rstrip("/") in ("https://www.wikipedia.org","http://www.wikipedia.org","www.wikipedia.org") and not prefs.get("homepage_is_newtabpage",False)
    if n==4:
        bindings=read_json(profile/"User/keybindings.json",[])
        return any(item.get("key")=="ctrl+j" and item.get("command")=="workbench.action.focusActiveEditorGroup"
                   and item.get("when")=="terminalFocus" for item in bindings)
    settings=read_json(profile/"User/settings.json",{})
    if n==1:
        return settings.get("workbench.colorTheme")=="Solarized Dark"
    if n==7:
        return settings.get("files.exclude",{}).get("**/__pycache__") is True
    return False


def run(n):
    case=CASES[n-1]
    root=Path(tempfile.mkdtemp(prefix=f"trial-{n}-",dir=OUTPUT))
    d=Desktop()
    report=None
    ok=False
    try:
        d.open(case["app"],root,PAGES.get(n,"about:blank"))
        wait(2,d.h)
        if n==8:
            setup_tabs(d,root)
        # No model call or screenshot upload on an unsafe starting window.
        inspect(d.h)
        print("Starting",n,flush=True)
        date=datetime.date.today()
        report=run_task(d,case["goal"])
        if n in (2,5,8,9,10) and gui.IsWindow(d.h) and pid(d.h)==d.owned[d.h]:
            ok=current(n,d.h,date)
    finally:
        d.close()
        if report is not None:
            if n in (1,3,4,6,7):
                try:
                    for _ in range(6):
                        wait(.8)
                        ok=saved(n,root)
                        if ok:
                            break
                except Exception as exc:
                    report["check_error"]=type(exc).__name__
            row=dict(n=n,passed=ok,**report)
            with LOG.open("a",encoding="utf8") as out:
                print(json.dumps(row),file=out)
            print("Result",n,ok,report["end"],report["seconds"],len(report["steps"]),flush=True)
            if report["end"] in ("VoiceError","ConnectionClosed","paused on mouse movement","stopped","low image token count"):
                raise Stop(report["end"])


if __name__=="__main__":
    for number in map(int,sys.argv[1:]):
        if LOG.exists() and any(json.loads(s)["n"]==number for s in LOG.read_text().splitlines()):
            raise Stop("already attempted")
        run(number)
