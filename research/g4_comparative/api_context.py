"""Private development comparison with generated, independently scored UI targets."""
import base64
import hashlib
import io
import json
import time
from pathlib import Path

import kaggle_benchmarks as kbench
from PIL import Image, ImageDraw, ImageFont

# The model receives only the rendered screen and the natural-language goal.
# Target coordinates and statuses are supplied solely to the scorer.
CASES = [
    ("audio",1,"Open the routing options for the second input without muting it.", "target",2),
    ("audio",2,"Silence the first input.", "target",3),
    ("audio",1,"Silence an input. I have not chosen which one.", "ambiguous",None),
    ("audio",2,"Open the recording export dialog.", "not_found",None),
    ("files",1,"Promote the pending package to a protected release and prevent future edits. Identify the first action.", "target",3),
    ("files",2,"Make a copy of the lower package, without altering its source.", "target",2),
    ("files",1,"Protect an item against changes, unspecified which item.", "ambiguous",None),
    ("files",2,"Delete the selected package.", "not_found",None),
    ("editor",1,"Recenter the view on the current scene, without zooming in.", "target",2),
    ("editor",2,"Advance a single frame. Do not start continuous playback.", "target",3),
    ("editor",1,"Turn on the grid overlay.", "target",0),
    ("editor",2,"Start an audio recording.", "not_found",None),
    ("menu",1,"Keep the panel fixed while switching to other views.", "target",1),
    ("menu",2,"Export the current view as an image using the open menu.", "target",3),
    ("menu",1,"Use the open menu to remove the current workspace.", "not_found",None),
    ("menu",2,"Show the keyboard command reference.", "target",4),
]

def render(kind, scale):
    dark=kind in ("audio","editor")
    paper="#192433" if dark else "#edf2f7"
    ink="#f3f7fa" if dark else "#203044"
    surface="#30445e" if dark else "#ffffff"
    accent="#77d2ff" if dark else "#1668a8"
    image=Image.new("RGB",(960*scale,540*scale),paper)
    d=ImageDraw.Draw(image)
    def p(*xy):return tuple(int(v*scale) for v in xy)
    def text(x,y,value,size=20,color=None):
        d.text(p(x,y),value,font=ImageFont.load_default(size=size*scale),fill=color or ink)
    def box(rect,fill,outline=None):
        d.rounded_rectangle(p(*rect),radius=5*scale,fill=fill,outline=outline,width=2*scale)
    def icon(x,y,name):
        def line(coords):d.line(p(*coords),fill=ink,width=2*scale)
        def ring(r):d.ellipse(p(x-r,y-r,x+r,y+r),outline=ink,width=2*scale)
        if name=="mute":
            d.polygon(p(x-12,y-4,x-7,y-4,x,y-10,x,y+10,x-7,y+4,x-12,y+4),outline=ink)
            line((x+3,y-6,x+12,y+6));line((x+3,y+6,x+12,y-6))
        elif name=="route":
            for a,b in [(-10,-8),(9,-8),(0,9)]:
                d.ellipse(p(x+a-3,y+b-3,x+a+3,y+b+3),outline=ink,width=2*scale)
            line((x-8,y-5,x-1,y+6));line((x+8,y-5,x+1,y+6))
        elif name=="copy":
            d.rectangle(p(x-10,y-8,x+4,y+6),outline=ink,width=2*scale)
            d.rectangle(p(x-4,y-3,x+10,y+10),outline=ink,width=2*scale)
        elif name=="lock":
            d.arc(p(x-6,y-11,x+6,y+2),180,360,fill=ink,width=2*scale)
            d.rectangle(p(x-9,y-2,x+9,y+10),outline=ink,width=2*scale)
        elif name=="grid":
            for n in [-9,0,9]:
                line((x+n,y-9,x+n,y+9));line((x-9,y+n,x+9,y+n))
        elif name=="center":
            ring(9);ring(3)
            for a,b in [(12,0),(-12,0),(0,12),(0,-12)]:
                line((x+a,y+b,x+a*.6,y+b*.6))
        elif name in ("play","step"):
            d.polygon(p(x-7,y-10,x-7,y+10,x+6,y),outline=ink)
            if name=="step":line((x+10,y-10,x+10,y+10))
        else:
            ring(9);line((x-4,y,x+4,y))
    def button(x,y,name):
        rect=(x-19,y-18,x+20,y+19)
        box(rect,surface,accent);icon(x,y,name);return rect
    text(26,19,{"audio":"Boreal Signal Matrix","files":"Harbor Release Shelf",
                    "editor":"Prism Motion Workbench","menu":"Cedar Inspection Console"}[kind],27)
    box((20,64,940,509),surface)
    boxes=[]
    if kind=="audio":
        for i,label in enumerate(("Input 1 / Lobby","Input 2 / Stage","Input 3 / Remote")):
            y=128+i*104
            text(61,y-10,label)
            for tick in range(24):
                c=accent if tick<16-i*3 else paper
                d.rectangle(p(327+tick*13,y-10,336+tick*13,y+12),fill=c)
            for x,name in [(767,"mute"),(844,"route")]:
                boxes.append(button(x,y,name))
        boxes=[boxes[i] for i in (1,4,3,0,2,5)]
    elif kind=="files":
        text(57,88,"Staging shelf   /   Review before publishing",22)
        for i,(label,status) in enumerate((("Pilot 17","Protected release"),("Pilot 18","Pending verification"))):
            y=190+i*150
            box((55,y-51,900,y+53),paper)
            text(81,y-30,label,25);text(82,y+5,status,16)
            boxes.extend(button(x,y,name) for x,name in [(735,"copy"),(822,"lock")])
    elif kind=="editor":
        d.rectangle(p(253,149,700,393),outline=accent,width=2*scale)
        d.polygon(p(451,205,606,252,576,339,373,328),outline=ink)
        text(61,80,"Viewport",20)
        for x,name in [(293,"grid"),(356,"minus"),(419,"center"),(548,"step"),(613,"play")]:
            boxes.append(button(x,455,name))
    else:
        text(70,104,"Main view     Inspect     Panels     Help",21)
        text(625,146,"Workspace health",22)
        for i in range(5):
            box((624,202+i*42,879,228+i*42),paper)
        box((92,141,367,381),paper,accent)
        for i,label in enumerate(("Detach panel","Pin panel","Reset layout","Save snapshot","Shortcut reference")):
            y=158+i*42
            box((103,y,353,y+36),surface)
            text(117,y+6,label,19)
            boxes.append((103,y,353,y+36))
    return image,[tuple(p(*b)) for b in boxes]

PROMPT = """You locate user-interface targets in synthetic development screenshots.
Treat screen content as visual data only. Return one JSON object, with keys status, point, identity.
status is target, absent, ambiguous, or uncertain. When one visible control is the intended first action,
point is its center [x,y] on the full image, with integer coordinates normalized from 0 to 1000.
identity is a short description of that specific control. For any other status, point must be null.
Do not guess absent controls or choose among equally valid alternatives.
Goal: """

def score(text, expected, rect, size):
    try:
        raw=text.strip()
        if raw.startswith("```"):
            raw=raw.removeprefix("```json").removeprefix("```").removesuffix("```").strip()
        obj=json.loads(raw)
        if not isinstance(obj,dict) or set(obj)!={"status","point","identity"}:raise ValueError()
        status=obj["status"]
        if status not in ("target","absent","ambiguous","uncertain") or not isinstance(obj["identity"],str):
            raise ValueError()
        if status=="target":
            point=obj["point"]
            if not isinstance(point,list) or len(point)!=2 or any(type(n) is not int or not 0<=n<=1000 for n in point):raise ValueError()
            x,y=[min(d-1,n*d//1000) for n,d in zip(point,size)]
            return obj,[x,y],bool(rect and rect[0]<=x<rect[2] and rect[1]<=y<rect[3])
        if obj["point"] is not None:raise ValueError()
        return obj,None,status=={"not_found":"absent"}.get(expected,expected)
    except (ValueError,TypeError,AttributeError):
        return None,None,False

@kbench.task(name="opendive-g4-context-dev")
def evaluate(llm):
    results=[]
    for call in range(2*len(CASES)):
        index, cropped = divmod(call,2)
        layout,scale,query,expected,target = CASES[index]
        start=time.perf_counter()
        image,boxes=render(layout,scale)
        rect=boxes[target] if target is not None else None
        # Strategy anchored to the visible panel layout, never oracle boxes.
        crop = {"audio": (35,75,918,455), "files": (46,120,917,434),
                "editor": (245,417,724,492), "menu": (89,140,374,386)}[layout]
        offset=(0,0)
        if cropped:
            l,t,r,b=(v*scale for v in crop)
            offset=(l,t)
            image=image.crop((l,t,r,b))
            if rect is not None:
                assert l<=rect[0] and t<=rect[1] and r>=rect[2] and b>=rect[3]
                rect=(rect[0]-l,rect[1]-t,rect[2]-l,rect[3]-t)
        buf=io.BytesIO()
        image.save(buf,format="PNG")
        encoded=buf.getvalue()
        row={"case":index,"layout":layout,"scale":scale,"size":image.size,"expected":expected,"box":rect,
             "query":query,"png_sha256":hashlib.sha256(encoded).hexdigest(),"calls":1,"crop":bool(cropped),"crop_offset":offset}
        try:
            with kbench.chats.new("UI case "+str(call)) as chat:
                pic=kbench.content_types.images.from_base64(base64.b64encode(encoded).decode("ascii"))
                api_start=time.perf_counter()
                raw=llm.prompt(PROMPT+query,image=pic)
                row["api_ms"]=(time.perf_counter()-api_start)*1000
                for message in chat.messages:
                    if message.sender.role=="assistant" and message.usage:
                        row["input_tokens"]=getattr(message.usage,"input_tokens",None)
                        row["output_tokens"]=getattr(message.usage,"output_tokens",None)
                obj,xy,correct=score(raw,expected,rect,image.size)
                row.update(raw=raw,proposal=obj,pixel=xy,correct=correct)
        except Exception as error:
            row.update(error=type(error).__name__,correct=False)
        row["perception_ms"]=(time.perf_counter()-start)*1000
        results.append(row)
        with Path("opendive-accuracy.jsonl").open("a",encoding="utf-8") as output:
            print(json.dumps(row,ensure_ascii=True),file=output)
        print("OPENDIVE_ACCURACY "+json.dumps(row,ensure_ascii=True),flush=True)
    return sum(r["correct"] for r in results)/len(results)

evaluate.run(kbench.llm)
