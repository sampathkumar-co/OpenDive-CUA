"""Evaluate Decision 2 verification of a cheap model point on the same public pilot."""
import argparse
import hashlib
import io
import json
import math
import os
from pathlib import Path

from PIL import Image, ImageDraw

from benchmark_decision_grounding import decide, image_part
from benchmark_bound_grounding import sha_image


def encode(image):
    buf=io.BytesIO()
    image.save(buf,format="PNG",optimize=True)
    return buf.getvalue()


def marked_probe(original, point):
    x,y=(point[0]*original.width/1000,point[1]*original.height/1000)
    context=original.copy()
    context.thumbnail((1024,768),Image.Resampling.LANCZOS)
    clipped=(max(0,math.floor(x)-128),max(0,math.floor(y)-96),
             min(original.width,math.ceil(x)+128),min(original.height,math.ceil(y)+96))
    detail=original.crop(clipped)
    def marker(image, px, py):
        draw=ImageDraw.Draw(image)
        for line in ((px-13,py,px-5,py),(px+5,py,px+13,py),
                     (px,py-13,px,py-5),(px,py+5,px,py+13)):
            draw.line(line,fill="#202020",width=5)
            draw.line(line,fill="#ff38cd",width=2)
    marker(context,x*context.width/original.width,y*context.height/original.height)
    marker(detail,x-clipped[0],y-clipped[1])
    return encode(context),encode(detail),clipped


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("pilot",type=Path)
    parser.add_argument("luna",type=Path)
    parser.add_argument("sol",type=Path)
    parser.add_argument("output",type=Path)
    parser.add_argument("--confirmed-free-project",action="store_true",required=True)
    parser.add_argument("--resume",action="store_true",help="Continue unattempted cases after the quota window resets")
    args=parser.parse_args()
    key=os.environ["GEMINI_API_KEY"]
    luna={row["id"]:row for row in (json.loads(line) for line in args.luna.read_text().splitlines())}
    sol={row["id"]:row for row in (json.loads(line) for line in args.sol.read_text().splitlines())}
    root=args.pilot/"hosted-data"
    manifest=json.loads((root/"manifest.json").read_text(encoding="utf-8-sig"))
    previous=[json.loads(line) for line in args.output.read_text(encoding="utf-8").splitlines()] if args.resume else []
    expected_ids=[case["id"] for case in manifest["cases"]]
    if [row["case"] for row in previous]!=expected_ids[:len(previous)]:
        raise ValueError("Prior rows do not match the pilot order")
    with args.output.open("a" if args.resume else "x",encoding="utf-8",newline="\n") as stream:
        for case in manifest["cases"][len(previous):]:
            ident=case["id"]
            proposed=luna[ident]
            fallback=sol[ident]
            result=None
            accepted=False
            source_hash=case["sha256"]
            row={"case":ident,"target_type":case["ui_type"],"luna_input_ms":proposed["ms"],
                 "sol_input_ms":fallback["ms"],"cheap_correct":proposed["correct"],"fallback_correct":fallback["correct"],
                 "source_sha256":source_hash,"review_only":True}
            if (point:=proposed.get("point")) and not proposed.get("fenced"):
                data=(root/case["image_file"]).read_bytes()
                if hashlib.sha256(data).hexdigest()!=source_hash:
                    raise ValueError("public image checksum mismatch")
                original=Image.open(io.BytesIO(data)).convert("RGB")
                if list(original.size)!=case["img_size"]:
                    raise ValueError("public image dimensions mismatch")
                overview,detail,region=marked_probe(original,point)
                result=decide(key,[
                    {"type":"text","text":f"Requested interface control: {case['instruction']}. "
                     "The first image is the full view and the second is a crop from the same screenshot. "
                     "The magenta crosshair shows an untrusted proposed point. Verify where its center falls."},
                    image_part(overview),image_part(detail)],
                    {"on_target":{"type":"noul","instructions":"Is the center of the crosshair inside the actual clickable region of the requested control? Nearby, partial, or unclear matches are no."},
                     "ambiguous":{"type":"noul","instructions":"Does the visible interface contain multiple equally valid controls for the request?"}})
                answers=result.get("raw",{}).get("answers",{})
                p=answers.get("on_target",{}).get("noul",0)
                ambiguity=answers.get("ambiguous",{}).get("noul",1)
                accepted=p>=.85 and ambiguity<.25
                row.update(crop=region,proposed_point=point,image_digests=[sha_image(overview),sha_image(detail)])
            row.update(routed_to="luna" if accepted else "sol",correct=proposed["correct"] if accepted else fallback["correct"],
                       accepted_wrong=accepted and not proposed["correct"],response=result)
            stream.write(json.dumps(row)+"\n")
            stream.flush()
            print(ident,row["routed_to"],row["correct"],flush=True)
            if result and result.get("error") in ("HTTP 400","HTTP 403","HTTP 404","HTTP 429"):
                break


if __name__=="__main__":
    main()
