"""Measure candidate recall at native scale, before any model sees a candidate."""
import argparse
import base64
from collections import Counter
from contextlib import contextmanager
import hashlib
import io
import json
from pathlib import Path
import subprocess
import time

from PIL import Image

from benchmark_bound_grounding import encode_observation, extents, overlap, sha_image
from benchmark_native_tile_recall import starts


@contextmanager
def collector(binary,mode):
    process=subprocess.Popen([str(binary),"adaptive",mode,"--stream"],stdin=subprocess.PIPE,
                             stdout=subprocess.PIPE,text=True,encoding="utf-8")
    try:
        def observe(encoded,size):
            packet=json.dumps({"png_base64":base64.b64encode(encoded).decode("ascii"),
                               "width":size[0],"height":size[1]})
            process.stdin.write(packet+"\n")
            process.stdin.flush()
            line=process.stdout.readline()
            if not line:
                raise RuntimeError("candidate worker did not return a response")
            row=json.loads(line)
            if row["image_sha256_base64"]!=sha_image(encoded) or row["authority"]!="review_only" or row["input_dispatched"]:
                raise ValueError("candidate worker report is not bound to the input image")
            return row
        yield observe
    finally:
        process.stdin.close()
        try:
            process.wait(timeout=10)
        except subprocess.TimeoutExpired:
            process.kill()
            process.wait()
        process.stdout.close()


def tiles(image):
    max_width,max_height,overlap_pixels=512,384,64
    def split(frame,x,y):
        png=encode_observation(frame)
        if len(png)<=320_000:
            yield frame,x,y,png
            return
        width,height=frame.size
        if max(width,height)<96:
            raise ValueError("pixel block exceeds local IPC budget")
        if width>=height:
            midpoint=width//2
            yield from split(frame.crop((0,0,midpoint+24,height)),x,y)
            yield from split(frame.crop((midpoint-24,0,width,height)),x+midpoint-24,y)
        else:
            midpoint=height//2
            yield from split(frame.crop((0,0,width,midpoint+24)),x,y)
            yield from split(frame.crop((0,midpoint-24,width,height)),x,y+midpoint-24)
    for y in starts(image.height,max_height,overlap_pixels):
        for x in starts(image.width,max_width,overlap_pixels):
            block=image.crop((x,y,min(image.width,x+max_width),min(image.height,y+max_height)))
            yield from split(block,x,y)


def bounds(result, reference):
    boxes=list(result)
    best=max((overlap(reference,b) for b in boxes),default=0)
    # Prioritize a stable representative from each spatial cell. This budgeted
    # arm is query-independent; it never ranks using ground truth.
    cells={}
    for box in boxes:
        key=(box[0]//128,box[1]//128)
        cells.setdefault(key,[]).append(box)
    budget=[]
    for index in range(max(map(len,cells.values()),default=0)):
        for group in cells.values():
            if index<len(group):
                budget.append(group[index])
                if len(budget)==128:
                    break
        if len(budget)==128:
            break
    return best,max((overlap(reference,b) for b in budget),default=0)


def compare(args):
    root=args.manifest.parent
    data=json.loads(args.manifest.read_text(encoding="utf-8-sig"))
    with collector(args.binary,"--local-visual-candidates") as legacy, collector(args.binary,"--review-visual-candidates") as new:
        with args.output.open("x",encoding="utf-8",newline="\n") as output:
            for case in data["cases"]:
                raw=(root/case["image_file"]).read_bytes()
                if hashlib.sha256(raw).hexdigest()!=case["sha256"]:
                    raise ValueError("public candidate input hash mismatch")
                image=Image.open(io.BytesIO(raw)).convert("RGB")
                if list(image.size)!=case["img_size"]:
                    raise ValueError("public candidate input dimensions mismatch")
                regions=({}, {})
                timings=([], [])
                stages=Counter()
                tiles_seen=0
                started=time.perf_counter()
                for part,x,y,png in tiles(image):
                    tiles_seen+=1
                    for i,observe in enumerate((legacy,new)):
                        start=time.perf_counter()
                        result=observe(png,part.size)
                        timings[i].append(round((time.perf_counter()-start)*1000,3))
                        if i:
                            stages.update({f"{k}_us":v for k,v in result["timings_us"].items()})
                            stages[f"ocr_{result['ocr_status']}"]+=1
                            stages["truncated"]+=result["inventory_truncated"]
                        for candidate in result["candidates"]:
                            l,t,r,b=extents(candidate["region"])
                            region=(l+x,t+y,r+x,b+y)
                            regions[i].setdefault(region,set()).update(candidate.get("sources",["legacy"]))
                expected=case["bbox"]
                arm=[]
                for data,times in zip(regions,timings,strict=True):
                    all_recall,budget_recall=bounds(data,expected)
                    per_source={s:max((overlap(expected,box) for box,source in data.items() if s in source),default=0)
                                for s in sorted({name for values in data.values() for name in values})}
                    arm.append({"candidates":[{"region":k,"sources":sorted(v)} for k,v in data.items()],
                                "best_iou":all_recall,"best_iou_128":budget_recall,
                                "best_iou_by_source":per_source,"tile_wall_ms":times})
                row={"case":case["id"],"type":case["ui_type"],"source_sha256":case["sha256"],
                     "size":image.size,"reference":expected,"tiles":tiles_seen,"legacy":arm[0],"expanded":arm[1],
                     "expanded_stage_totals":stages,"wall_ms":round((time.perf_counter()-started)*1000,3)}
                output.write(json.dumps(row,separators=(",",":"))+"\n")
                output.flush()
                print(case["id"],tiles_seen,arm[0]["best_iou"],arm[1]["best_iou"],arm[1]["best_iou_128"],flush=True)


def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("binary",type=Path)
    p.add_argument("manifest",type=Path)
    p.add_argument("output",type=Path)
    compare(p.parse_args())


if __name__=="__main__":
    main()
