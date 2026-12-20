"""Review-only same-screen pointing feedback experiment. No desktop input.

Run from the OpenDive repository root. No network access unless --live and
--confirmed-free-project are both provided. Synthetic screens are generated
locally; target rectangles never enter the model prompts or feedback.
"""
import argparse
import base64
import hashlib
import io
import json
import os
from pathlib import Path
import random
import statistics
import sys
import time
from uuid import uuid4

ARMS = ("cold", "landmarks_no_feedback", "landmarks_feedback")
ROOT = Path(__file__).resolve().parents[2]


def target_hit(raw, bbox, dimensions):
    if not isinstance(raw, dict) or raw.get("status") != "target":
        return False
    x, y = raw.get("x"), raw.get("y")
    if type(x) is not int or type(y) is not int or not (0 <= x < 1000 and 0 <= y < 1000):
        return False
    w, h = dimensions
    l, t, r, b = bbox
    return l <= x*w/1000 < r and t <= y*h/1000 < b


def center(bb, size):
    l, t, r, b = bb
    w, h = size
    return round((l+r)*500/w), round((t+b)*500/h)


def feedback(raw, truth):
    out = {"executed": False}
    if truth is None:
        return out
    x, y = truth
    out.update({"landmark_center": {"x": x, "y": y}, "coordinates": "normalized_1000"})
    if raw.get("status") == "target":
        out["prediction_error"] = {"x": raw["x"]-x, "y": raw["y"]-y}
    return out


def valid(raw, nonce):
    if not isinstance(raw, dict) or set(raw) != {"turn", "status", "x", "y"} or raw["turn"] != nonce:
        return False
    x, y = raw["x"], raw["y"]
    if type(x) is not int or type(y) is not int:
        return False
    if raw["status"] == "target":
        return 0 <= x < 1000 and 0 <= y < 1000
    return raw["status"] in ("not_found", "ambiguous", "uncertain") and x == y == -1


def fixtures():
    from PIL import Image, ImageDraw, ImageFont
    w, h = 1280, 832
    font = ImageFont.load_default(size=20)
    small = ImageFont.load_default(size=16)
    names = ["Export", "Import", "Refresh", "Preview", "Merge", "Restore", "Settings", "Filter"]
    for i in range(8):
        rng = random.Random(20261220+i)
        im = Image.new("RGB", (w,h), "#f4f6f8")
        d = ImageDraw.Draw(im)
        d.rectangle((0,0,w,60), fill="#21354e")
        d.text((28,30), "Workspace overview", font=font, anchor="lm", fill="white")
        d.rectangle((20,75,255,810),fill="#e6eaf0")
        d.text((34,95),"Project navigation",font=small,fill="#1d2732")
        d.rectangle((270,75,1260,810),fill="white",outline="#9eabb8",width=2)
        mark = [d.textbbox((28,30), "Workspace overview", font=font, anchor="lm"),
                d.textbbox((34,95), "Project navigation", font=small)]
        # Same visual landmarks across arms; each independently generated layout is held fixed.
        # Target positions differ by case; all eight labels remain visible.
        slots = [(315+305*c,155+150*r) for r in range(3) for c in range(3)]
        rng.shuffle(slots)
        boxes = {}
        for name,(x,y) in zip(names,slots):
            bw,bh = rng.choice([76,98,122]),rng.choice([30,40,52])
            bb=(x,y,x+bw,y+bh)
            d.rounded_rectangle(bb,3,fill="#d6e1ee",outline="#668099",width=1)
            d.text(((bb[0]+bb[2])/2,(bb[1]+bb[3])/2),name,font=small,anchor="mm",fill="#172c43")
            boxes[name]=bb
            for j in range(3):
                d.line((x,y+bh+11+j*8,x+min(150, bw+20),y+bh+11+j*8),fill="#c3cbd4")
        target=names[i]
        out=io.BytesIO()
        im.save(out,format="JPEG",quality=90,optimize=True,subsampling=0)
        yield {"id":f"synthetic-{i:02d}","image":out.getvalue(),"size":im.size,
               "query":f'Locate the "{target}" button.',"bbox":boxes[target],
               "landmarks":[("Workspace overview",center(mark[0],im.size)),
                            ("Project navigation",center(mark[1],im.size))]}


def real_cases(path):
    # Explicit independent landmark annotation is required for real screenshots.
    # Manifest format: cases[{id,image,sha256,query,bbox,landmarks:[{label,bbox},...]}].
    from PIL import Image
    root=path.parent.resolve()
    data=json.loads(path.read_text(encoding="utf-8"))
    for row in data["cases"]:
        p=(root/row["image"]).resolve()
        if not p.is_relative_to(root):
            raise ValueError("image escapes manifest directory")
        raw=p.read_bytes()
        if hashlib.sha256(raw).hexdigest()!=row["sha256"]:
            raise ValueError("image hash mismatch")
        im=Image.open(io.BytesIO(raw)).convert("RGB")
        def check_box(b):
            l,t,r,bottom=b
            if not (0 <= l < r <= im.width and 0 <= t < bottom <= im.height):
                raise ValueError("invalid rectangle")
            return l,t,r,bottom
        target=check_box(row["bbox"])
        marks=[]
        if len(row["landmarks"]) != 2:
            raise ValueError("exactly two independent landmarks required")
        for m in row["landmarks"]:
            bb=check_box(m["bbox"])
            if max(bb[0],target[0])<min(bb[2],target[2]) and max(bb[1],target[1])<min(bb[3],target[3]):
                raise ValueError("landmark overlaps target")
            marks.append((m["label"],center(bb,im.size)))
        if marks[0][0]==marks[1][0]:
            raise ValueError("landmark names must be unique")
        out=io.BytesIO()
        im.save(out,format="JPEG",quality=90,optimize=True,subsampling=0)
        yield {"id":row["id"],"image":out.getvalue(),"size":im.size,"query":row["query"],
               "bbox":target,"landmarks":marks}


SCHEMA={"type":"OBJECT","required":["turn","status","x","y"],"properties":{
    "turn":{"type":"STRING"},
    "status":{"type":"STRING","enum":["target","not_found","ambiguous","uncertain"]},
    "x":{"type":"INTEGER"},"y":{"type":"INTEGER"}}}
SYSTEM=("You are a review-only screen observer. Locate the unique requested element. "
        "Use normalized x and y independently from 0 to 999, left to right and top to bottom. "
        "Copy the supplied turn ID exactly. Report one tool call per request. "
        "For ambiguity, absence or uncertainty report that status and x=y=-1. "
        "Learn from any landmark error feedback on this same screen. Never claim execution.")


def turn(api, tool, query, truth, deadline_seconds=16):
    from voice_live import usage_fields
    nonce=uuid4().hex[:10]
    msg=f"Turn {nonce}: {query}"
    if len(msg)>256:
        raise ValueError("query too long for existing transport")
    api.text(msg)
    start=time.monotonic()
    answer=None
    terminal=False
    usage=[]
    while time.monotonic()-start < deadline_seconds:
        event=api.read(.10) or {}
        if "toolCallCancellation" in event or event.get("serverContent",{}).get("interrupted"):
            raise RuntimeError("interrupted")
        if u:=usage_fields(event.get("usageMetadata")):
            usage.append(u)
        for call in event.get("toolCall",{}).get("functionCalls",[]):
            if answer is not None or terminal or call.get("name")!=tool or not call.get("id") or not valid(call.get("args"),nonce):
                raise RuntimeError("unbound or duplicate callback")
            answer=call["args"]
            api.send({"toolResponse":{"functionResponses":[{"name":tool,"id":call["id"],
                        "response":feedback(answer,truth)}]}})
        if event.get("serverContent",{}).get("turnComplete"):
            terminal=True
        if terminal and answer is not None and usage:
            return {"raw":answer,"usage":usage,"ms":round((time.monotonic()-start)*1000,3)}
    raise RuntimeError("incomplete turn")


def guard(api, duration):
    deadline=time.monotonic()+duration
    while time.monotonic()<deadline:
        event=api.read(min(.1,max(.001,deadline-time.monotonic()))) or {}
        if {"toolCall","toolCallCancellation","serverContent","goAway"} & event.keys():
            raise RuntimeError("unsolicited traffic between turns")


def run_arm(case, arm, key):
    sys.path.insert(0,str(ROOT/"tools"))
    from benchmark_free_grounding import ExperimentConfig
    from voice_live import GeminiLive
    config=ExperimentConfig("gemini-4-live")
    config.media_resolution="MEDIA_RESOLUTION_HIGH"
    tool="observe_"+uuid4().hex
    config.declaration={"name":tool,"description":"Report an observation only. Does not click.","parameters":SCHEMA}
    api=GeminiLive(config,key,system=SYSTEM)
    record={"case":case["id"],"arm":arm,"model":"gemini-4-live","media_resolution":"HIGH",
            "image_sha256":hashlib.sha256(case["image"]).hexdigest(),"size":case["size"],
            "turns":[],"correct":False}
    start=time.monotonic()
    try:
        if len(case["image"])>300_000:
            raise RuntimeError("image exceeds research transport budget")
        api.connect()
        api.image(base64.b64encode(case["image"]).decode("ascii"),"image/jpeg")
        guard(api,1.25)
        if arm!="cold":
            for label,truth in case["landmarks"]:
                record["turns"].append(turn(api,tool,f'Point to the visible text "{label}".',
                                           truth if arm=="landmarks_feedback" else None))
                guard(api,.25)
        final=turn(api,tool,case["query"],None)
        record["turns"].append(final)
        if not any(d.get("modality") in ("IMAGE","VIDEO") and d.get("tokenCount",0)>0
                   for t in record["turns"] for u in t["usage"] for d in u.get("promptTokensDetails",[])):
            raise RuntimeError("no image token accounting")
        record["correct"]=target_hit(final["raw"],case["bbox"],case["size"])
    except Exception as exc:
        # Avoid leaking provider credentials or raw response bodies into output.
        record["error"]=type(exc).__name__
        if isinstance(exc,RuntimeError) and str(exc) in {
            "image exceeds research transport budget","unsolicited traffic between turns","incomplete turn",
            "interrupted","unbound or duplicate callback","no image token accounting"}:
            record["error"]=str(exc)
        if "429" in str(exc) or getattr(getattr(exc,"rcvd",None),"code",None) in (1008,1013):
            record["quota_or_policy_stop"]=True
    finally:
        api.close()
        record["wall_ms"]=round((time.monotonic()-start)*1000,3)
    return record


def replay(evidence):
    def rows(name):
        return [json.loads(line) for line in (evidence/name).read_text(encoding="utf-8").splitlines() if line]
    train=[r for r in rows("gemini-4-live-wire.jsonl") if r["arm"]=="native" and r.get("native_point")]
    fresh=rows("gemini-4-live-wire-fresh.jsonl")
    def err(r,axis):
        b=r["reference"]
        return (r["native_point"][axis]-(b[axis]+b[axis+2])/2)*1000/r["dimensions"][axis]
    dx,dy=[statistics.median(err(r,i) for r in train) for i in range(2)]
    hits=[]
    for r in fresh:
        if not r.get("native_point"):
            continue
        x,y=r["native_point"]
        w,h=r["dimensions"]
        x-=dx*w/1000
        y-=dy*h/1000
        l,t,rr,b=r["reference"]
        if l<=x<rr and t<=y<b:
            hits.append(r["case"])
    return {"diagnostic_only":True,"train_valid":len(train),"median_bias_normalized":[dx,dy],
            "fresh_n":len(fresh),"baseline_hits":sum(bool(r["correct"]) for r in fresh),
            "corrected_hits":len(hits),"corrected_case_ids":hits}


def selftest():
    cases=list(fixtures())
    assert len(cases)==8 and len({hashlib.sha256(c["image"]).digest() for c in cases})==8
    for c in cases:
        assert len(c["image"])<=300_000
        x,y=center(c["bbox"],c["size"])
        a={"turn":"test","status":"target","x":x,"y":y}
        assert valid(a,"test") and target_hit(a,c["bbox"],c["size"])
        assert not valid(a,"other") and not valid({**a,"x":True},"test")
        assert feedback(a,None)=={"executed":False}
        for _,landmark in c["landmarks"]:
            f=feedback(a,landmark)
            assert f["executed"] is False and f["landmark_center"]==dict(zip(("x","y"),landmark))
            assert not target_hit({"status":"target","x":landmark[0],"y":landmark[1]},c["bbox"],c["size"])
    assert valid({"turn":"a","status":"uncertain","x":-1,"y":-1},"a")
    # Exercise the transport-facing state machine with a scripted fake.
    # This proves local handling, not Gemini's behavior.
    from types import SimpleNamespace
    class Fake:
        def __init__(self, stale=False):
            self.stale=stale
            self.sent=[]
        def text(self, msg):
            nonce=msg.split()[1].rstrip(":")
            if self.stale:
                nonce="old-turn"
            self.events=[
                {"toolCall":{"functionCalls":[{"name":"observe","id":"fake",
                    "args":{"turn":nonce,"status":"target","x":100,"y":200}}]}},
                {"usageMetadata":{"promptTokenCount":10}},
                {"serverContent":{"turnComplete":True}}]
        def read(self, timeout):
            return self.events.pop(0) if self.events else None
        def send(self, v):
            self.sent.append(v)
    prior=sys.modules.get("voice_live")
    sys.modules["voice_live"]=SimpleNamespace(usage_fields=lambda u: u or {})
    try:
        api=Fake()
        result=turn(api,"observe","Point at landmark.",(130,180))
        assert result["raw"]["x"]==100
        response=api.sent[0]["toolResponse"]["functionResponses"][0]["response"]
        assert response["prediction_error"]=={"x":-30,"y":20}
        assert response["executed"] is False
        api=Fake(stale=True)
        try:
            turn(api,"observe","Point at landmark.",None)
        except RuntimeError as e:
            assert str(e)=="unbound or duplicate callback" and not api.sent
        else:
            raise AssertionError("stale callback passed")
    finally:
        if prior is None:
            del sys.modules["voice_live"]
        else:
            sys.modules["voice_live"]=prior
    print("PASS: 8 fixtures, image budget, scoring, landmark isolation, strict callback, fake-turn feedback and stale rejection")


def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("--live",action="store_true")
    p.add_argument("--confirmed-free-project",action="store_true")
    p.add_argument("--manifest",type=Path)
    p.add_argument("--output",type=Path)
    p.add_argument("--replay",type=Path)
    opts=p.parse_args()
    if opts.replay:
        print(json.dumps(replay(opts.replay),indent=2))
    if not opts.live:
        selftest()
        return
    if not opts.confirmed_free_project or opts.output is None:
        p.error("live runs require a confirmed billing-disabled project and a new output path")
    key=os.environ.get("GEMINI_API_KEY")
    if not key:
        p.error("GEMINI_API_KEY is not available")
    cases=list(real_cases(opts.manifest) if opts.manifest else fixtures())
    with opts.output.open("x",encoding="utf-8",newline="\n") as stream:
        for i,c in enumerate(cases):
            # Rotate arm order across screens to balance position; never reuse sockets across arms.
            for arm in ARMS[i%3:]+ARMS[:i%3]:
                r=run_arm(c,arm,key)
                stream.write(json.dumps(r)+"\n");stream.flush()
                print(c["id"],arm,r["correct"],r.get("error",""),flush=True)
                if r.get("quota_or_policy_stop"):
                    return
                time.sleep(1)


if __name__=="__main__":
    main()
