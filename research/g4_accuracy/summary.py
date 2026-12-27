"""Aggregate raw inference rows with local independent rectangle checks."""
import json
import math
from pathlib import Path
from statistics import median
import sys


def summary(rows):
    totals={"calls":0,"targets":0,"hits":0,"absent":0,"absent_rejected":0,
            "ambiguous":0,"ambiguity_rejected":0,"false_targets":0,"correct":0,"errors":0}
    times=[]
    tokens=[0,0,0]
    for row in rows:
        totals["calls"]+=row.get("calls",0)
        expected=row["expected"]
        proposal=row.get("proposal") or {}
        status=proposal.get("status")
        correctness=False
        if expected=="target":
            totals["targets"]+=1
            pixel=row.get("pixel")
            rect=row.get("box")
            if status=="target" and pixel is not None and rect is not None:
                x,y=pixel
                correctness=rect[0]<=x<rect[2] and rect[1]<=y<rect[3]
            totals["hits"]+=correctness
        elif expected=="not_found":
            totals["absent"]+=1
            correctness=status in ("absent","not_found") and row.get("pixel") is None
            totals["absent_rejected"]+=correctness
        elif expected=="ambiguous":
            totals["ambiguous"]+=1
            correctness=status=="ambiguous" and row.get("pixel") is None
            totals["ambiguity_rejected"]+=correctness
        else:
            raise ValueError("unexpected oracle label")
        totals["false_targets"]+= expected!="target" and status=="target"
        totals["correct"]+=correctness
        totals["errors"]+=bool(row.get("error")) or not proposal
        assert bool(row["correct"])==correctness, row
        if "perception_ms" in row:
            times.append(row["perception_ms"])
        if isinstance(row.get("input_tokens"),int) and isinstance(row.get("output_tokens"),int):
            tokens[0]+=row["input_tokens"]
            tokens[1]+=row["output_tokens"]
            tokens[2]+=1
    times.sort()
    return dict(totals,perception_ms_median=round(median(times),2) if times else None,
        perception_ms_p95=round(times[math.ceil(len(times)*.95)-1],2) if times else None,
        token_input=tokens[0],token_output=tokens[1],token_reported_calls=tokens[2])


if __name__=="__main__":
    for name in sys.argv[1:]:
        p=Path(name)
        rows=[json.loads(s) for s in p.read_text("utf8").splitlines()]
        groups={}
        for row in rows:
            if "expected" in row:
                groups.setdefault(row.get("model",p.parent.parent.name),[]).append(row)
        for model, data in groups.items():
            print(json.dumps({"model":model,"file":str(p),**summary(data)}))
