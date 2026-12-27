"""Matched native-versus-resized screen transport for review-only grounding."""
import argparse
import hashlib
import io
import json
import math
import os
from pathlib import Path

from PIL import Image

POINT_SCHEMA={"type":"object","required":["status","x","y"],"properties":{
    "status":{"type":"string","enum":["target","not_found","ambiguous","uncertain"]},
    "x":{"type":"integer"},"y":{"type":"integer"}}}
NORM="Return the target's center as integer x and y on separate 0..1000 normalized axes."
PIXELS="Return the target's center as integer x and y in actual supplied image pixels."
LIMIT=300_000


def choose(manifest):
    def order(case):
        return hashlib.sha256(("opendive-native-wire-v1|"+case["id"]).encode()).digest()
    icons=sorted((row for row in manifest["cases"] if row["ui_type"]=="icon"),key=order)
    text=sorted((row for row in manifest["cases"] if row["ui_type"]=="text"),key=order)
    return icons[:4]+text[:4]


def jpeg(image):
    for quality in (90,80,70,60,50,40,30,20):
        stream=io.BytesIO()
        image.save(stream,format="JPEG",quality=quality,optimize=True,subsampling=0)
        if len(stream.getvalue())<=LIMIT:
            return stream.getvalue(),quality
    raise ValueError("native dimensions exceed reviewed JPEG transport budget")


def resized(image):
    w,h=image.size
    factor=min(1,math.sqrt(1920*1080/(w*h)))
    image=image.resize((int(w*factor),int(h*factor)),Image.Resampling.LANCZOS)
    # Same dimensional reduction policy as the preceding Live comparison.
    import zlib
    def sub_png_size(frame):
        raw=frame.tobytes()
        stride=frame.width*3
        rows=bytearray()
        for offset in range(0,len(raw),stride):
            row=raw[offset:offset+stride]
            rows.extend(b"\x01"+row[:3])
            rows.extend((row[i]-row[i-3])&255 for i in range(3,stride))
        return len(zlib.compress(rows))+57
    while sub_png_size(image)>260_000:
        image=image.resize((int(image.width*.8),int(image.height*.8)),Image.Resampling.LANCZOS)
    return image


def frame(root,row,arm):
    data=(root/row["image_file"]).read_bytes()
    if hashlib.sha256(data).hexdigest()!=row["sha256"]:
        raise ValueError("source screenshot hash mismatch")
    image=Image.open(io.BytesIO(data)).convert("RGB")
    if list(image.size)!=row["img_size"]:
        raise ValueError("source screenshot size mismatch")
    if arm=="resized":
        image=resized(image)
    return image


def point(raw,size,units):
    if not isinstance(raw,dict) or set(raw)!={"status","x","y"}:
        return None
    x,y=raw["x"],raw["y"]
    if raw["status"]!="target" or type(x) is not int or type(y) is not int:
        return None
    w,h=size
    if units=="pixel":
        return [x,y] if 0<=x<w and 0<=y<h else None
    if 0<=x<1000 and 0<=y<1000:
        return [x*w/1000,y*h/1000]
    return None


def result(case,arm,units,image,encoded,quality,raw,ms):
    pos=point(raw,image.size,units)
    w,h=case["img_size"]
    actual=[pos[0]*w/image.width,pos[1]*h/image.height] if pos else None
    l,t,r,b=case["bbox"]
    return {"case":case["id"],"target_type":case["ui_type"],"arm":arm,"units":units,
            "dimensions":list(image.size),"bytes":len(encoded),"jpeg_quality":quality,
            "wire_sha256":hashlib.sha256(encoded).hexdigest(),"source_sha256":case["sha256"],
            "reference":case["bbox"],"probe":raw,"native_point":actual,"wall_ms":ms,
            "correct":bool(actual and l<=actual[0]<r and t<=actual[1]<b)}



import time
import tempfile
import kaggle_benchmarks as kbench
from kaggle_benchmarks.content_types import images

@kbench.task(name="opendive-g4-matched-wire-strict")
def evaluate(llm) -> float:
    roots=[p for p in Path("/kaggle/input").rglob("manifest.json")
           if json.loads(p.read_text()).get("source")=="likaixin/ScreenSpot-Pro"]
    if len(roots)!=1:
        raise RuntimeError("Expected the existing private Windows pilot")
    manifest=json.loads(roots[0].read_text())
    total=0
    hits=0
    for index,case in enumerate(choose(manifest)):
        arms=("native","resized") if index%2==0 else ("resized","native")
        for arm in arms:
            observed=frame(roots[0].parent,case,arm)
            try:
                wire,quality=jpeg(observed)
            except ValueError:
                print("WIRE_CASE",json.dumps({"case":case["id"],"arm":arm,"correct":False,
                      "error":"transport_budget","dimensions":list(observed.size)}),flush=True)
                total+=1
                continue
            started=time.perf_counter()
            error=None
            raw=None
            text=None
            try:
                instruction=(NORM+" Report not_found, ambiguous, or uncertain with -1 for x and y if there is no unique visible target. "
                             f"Locate: {case['instruction']} Return raw JSON only with keys status, x, y, without Markdown. The only valid status for a uniquely located target is the literal 'target'. The other valid statuses are 'not_found', 'ambiguous', and 'uncertain'.")
                with tempfile.TemporaryDirectory() as folder:
                    path=Path(folder)/"observation.jpg"
                    path.write_bytes(wire)
                    with kbench.chats.new(case["id"]+"-"+arm):
                        text=str(llm.prompt(instruction,image=images.from_path(str(path))))
                raw=json.loads(text)
            except Exception as exc:
                error=type(exc).__name__
            row=result(case,arm,"normalized",observed,wire,quality,raw,
                       round((time.perf_counter()-started)*1000,3))
            row["raw_text"]=text
            row["error"]=error
            hits+=int(row["correct"])
            total+=1
            print("WIRE_CASE",json.dumps(row),flush=True)
    print("WIRE_RESULT",json.dumps({"checked":total,"correct":hits}),flush=True)
    return hits/total

# %%
evaluate.run(kbench.llm)
