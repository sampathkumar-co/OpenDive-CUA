"""Matched native-versus-resized screen transport for review-only grounding."""
import argparse
import hashlib
import io
import json
import math
import os
from pathlib import Path

from PIL import Image

from visual_transport_encoding import rgb_sub_rows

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
    while len(zlib.compress(rgb_sub_rows(image)))+57>260_000:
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
    elif arm=="medium":
        image=image.resize((int(image.width*.65),int(image.height*.65)),Image.Resampling.LANCZOS)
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


def result(case,arm,units,image,encoded,quality,raw,ms,crop=None):
    pos=point(raw,image.size,units)
    w,h=case["img_size"]
    if crop and pos:
        actual=[crop[0]+pos[0],crop[1]+pos[1]]
    else:
        actual=[pos[0]*w/image.width,pos[1]*h/image.height] if pos else None
    l,t,r,b=case["bbox"]
    return {"case":case["id"],"target_type":case["ui_type"],"arm":arm,"units":units,
            "dimensions":list(image.size),"bytes":len(encoded),"jpeg_quality":quality,
            "wire_sha256":hashlib.sha256(encoded).hexdigest(),"source_sha256":case["sha256"],
            "reference":case["bbox"],"probe":raw,"native_point":actual,"wall_ms":ms,
            "correct":bool(actual and l<=actual[0]<r and t<=actual[1]<b)}


def local(args):
    from benchmark_free_grounding import DIRECT, DIRECT_SCHEMA, live_call, projected
    from benchmark_bound_grounding import overlap
    from time import perf_counter
    root=args.pilot if (args.pilot/"manifest.json").is_file() else args.pilot/"hosted-data"
    manifest=json.loads((root/"manifest.json").read_text(encoding="utf-8-sig"))
    key=os.environ["GEMINI_API_KEY"]
    previous={}
    if args.crop_from:
        previous={row["case"]:row for row in
                  (json.loads(line) for line in args.crop_from.read_text(encoding="utf-8").splitlines())
                  if row["arm"]=="native"}
    seen=set()
    if args.resume:
        for line in args.output.read_text(encoding="utf-8").splitlines():
            row=json.loads(line)
            if row.get("model")!=args.model or (row["case"],row["arm"]) in seen:
                raise ValueError("existing results do not match the resumed model run")
            seen.add((row["case"],row["arm"]))
    with args.output.open("a" if args.resume else "x",encoding="utf-8",newline="\n") as out:
        for index,case in enumerate(choose(manifest)):
            arms=("native","resized") if index%2==0 else ("resized","native")
            if args.only or args.pixels or args.crop_from:
                arms=(args.only or "native",)
            for arm in arms:
                recorded_arm="targeted_crop" if args.crop_from else arm
                if (case["id"],recorded_arm) in seen:
                    continue
                units="pixel" if args.pixels else "normalized"
                started=perf_counter()
                image=frame(root,case,arm)
                crop=None
                if args.crop_from:
                    row=previous.get(case["id"],{})
                    if row.get("source_sha256")!=case["sha256"] or not row.get("native_point"):
                        out.write(json.dumps({"case":case["id"],"arm":"targeted_crop","correct":False,
                                              "unattempted":"no bound seed point","model":args.model})+"\n")
                        out.flush()
                        continue
                    x,y=map(int,row["native_point"])
                    crop=(max(0,x-256),max(0,y-192),min(image.width,x+256),min(image.height,y+192))
                    image=image.crop(crop)
                    arm="targeted_crop"
                try:
                    encoded,quality=jpeg(image)
                except ValueError:
                    row={"case":case["id"],"model":args.model,"arm":arm,"units":units,
                         "correct":False,"dimensions":list(image.size),"source_sha256":case["sha256"],
                         "error":"transport_budget","images_sent":0}
                    out.write(json.dumps(row)+"\n")
                    out.flush()
                    print(case["id"],arm,False,"transport_budget",flush=True)
                    continue
                preparation=round((perf_counter()-started)*1000,3)
                query=f"Locate: {case['instruction']}"
                if args.describe_resolution:
                    query+=f" The supplied image is {image.width} pixels wide and {image.height} pixels high."
                prompt=(PIXELS if units=="pixel" else NORM)+" Report not_found, ambiguous, or uncertain with -1 for x and y if there is no unique visible target."
                if args.boxes:
                    prompt=DIRECT
                audit=live_call(key,args.model,encoded,query,DIRECT_SCHEMA if args.boxes else POINT_SCHEMA,prompt,mime="image/jpeg",
                                media_resolution=args.media_resolution)
                item=result(case,arm,units,image,encoded,quality,audit.get("raw"),audit["wall_ms"],crop)
                if args.boxes:
                    item["units"]="normalized_box"
                    try:
                        box=projected(audit.get("raw"),image.size).get("box")
                    except ValueError:
                        box=None
                    if box:
                        width,height=case["img_size"]
                        projected_box=[v*(height/image.height if i%2 else width/image.width) for i,v in enumerate(box)]
                        x=(projected_box[0]+projected_box[2])/2
                        y=(projected_box[1]+projected_box[3])/2
                        l,t,r,b=case["bbox"]
                        item.update(native_point=[x,y],native_box=projected_box,box_iou=overlap(case["bbox"],projected_box),
                                    correct=l<=x<r and t<=y<b)
                item.update(model=args.model,preparation_ms=preparation,transport=audit,crop=crop)
                out.write(json.dumps(item)+"\n")
                out.flush()
                print(case["id"],arm,item["correct"],audit.get("error"),flush=True)
                if "429" in audit.get("error","") or audit.get("provider_close_code") in (1008,1013):
                    return


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("model",choices=("gemini-4-live","gemini-3.8-live"))
    parser.add_argument("pilot",type=Path)
    parser.add_argument("output",type=Path)
    shape=parser.add_mutually_exclusive_group()
    shape.add_argument("--pixels",action="store_true")
    shape.add_argument("--boxes",action="store_true")
    parser.add_argument("--only",choices=("native","resized","medium"))
    parser.add_argument("--describe-resolution",action="store_true")
    parser.add_argument("--crop-from",type=Path)
    parser.add_argument("--resume",action="store_true")
    parser.add_argument("--media-resolution",choices=("MEDIA_RESOLUTION_LOW","MEDIA_RESOLUTION_MEDIUM","MEDIA_RESOLUTION_HIGH"))
    parser.add_argument("--confirmed-free-project",action="store_true",required=True)
    args=parser.parse_args()
    if args.describe_resolution and not args.pixels:
        parser.error("explicit resolution is a control for the pixel-coordinate arm")
    if args.crop_from and (args.boxes or args.only not in (None,"native")):
        parser.error("crop replay requires point predictions and native pixels")
    local(args)


if __name__=="__main__":
    main()
