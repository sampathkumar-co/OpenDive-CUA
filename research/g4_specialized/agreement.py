"""Offline study of cross-model agreement. No mutation or authorization."""
import itertools
import json
import sys
from pathlib import Path


def read(file):
    return [json.loads(s) for s in Path(file).read_text().splitlines() if '"query"' in s]


def key(row):
    return row["category"],row["scale"],row["region"]


def proposal(row):
    """Recompute the projected point independent of any expected labels."""
    if "xy" not in row:
        return
    denominator = {"osunlp/UGround-V1-2B":1000, "showlab/ShowUI-2B":1}[row["model"]]
    x,y = row["xy"]
    assert 0<=x<=denominator and 0<=y<=denominator
    w,h = row["size"]
    l,t = row["offset"]
    point = [l+min(w-1,int(x/denominator*w)),t+min(h-1,int(y/denominator*h))]
    assert point==row["point"]
    return point


def compare(rows,detectors):
    for mode in ("fp16","nf4"):
        u = {key(r):r for r in rows if r["model"]=="osunlp/UGround-V1-2B" and r["mode"]==mode}
        v = {key(r):r for r in rows if r["model"]=="showlab/ShowUI-2B" and r["mode"]=="fp16"}
        if len(u)!=24 or u.keys()!=v.keys():
            print(mode,"incomplete")
            continue
        for id,a in u.items():
            b = v[id]
            assert a["png_sha256"]==b["png_sha256"] and a["query"]==b["query"]
            pa,pb = proposal(a),proposal(b)
            # Predeclared agreement tolerance relative to image height.
            accepted = bool(pa and pb and max(abs(i-j) for i,j in zip(pa,pb))<=.02*a["frame_size"][1])
            d=detectors.get(id)
            support=None
            if d and "detections" in d and pa:
                assert d["png_sha256"]==a["png_sha256"]
                x,y=[p-o for p,o in zip(pa,d["offset"])]
                support=sum(l<=x<r and t<=y<b for l,t,r,b,c in d["detections"])
            yield dict(id=id,mode=mode,accepted=accepted,correct=a["correct"] and b["correct"],
                       negative=a["expected"]!="target",support=support)


if __name__=="__main__":
    rows=read(sys.argv[1])
    detectors={key(r):r for r in read(sys.argv[2]) if r["mode"]=="fp32"}
    for mode,group in itertools.groupby(compare(rows,detectors),key=lambda r:r["mode"]):
        group=list(group)
        kept=[r for r in group if r["accepted"]]
        print(mode,"accepted",len(kept),"both correct",sum(r["correct"] for r in kept),
              "ambiguous or absent accepted",sum(r["negative"] for r in kept))
        print("Positive UGround points inside exactly one detected candidate",
              sum(r["support"]==1 for r in group if not r["negative"]),
              "of",sum(r["support"] is not None for r in group))

