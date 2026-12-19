"""Independent paired evaluator and replay of selective invocation policies."""
from collections import defaultdict
import json
from pathlib import Path
import sys

def read(path):
    for line in Path(path).read_text("utf-8-sig").splitlines():
        if line.strip():
            yield json.loads(line)

def correct(row):
    status=(row.get("proposal") or {}).get("status")
    if row["expected"]=="target":
        if status!="target" or row.get("pixel") is None:
            return False
        x,y=row["pixel"]
        l,t,r,b=row["box"]
        return l<=x<r and t<=y<b
    return row.get("pixel") is None and status=={"not_found":"absent"}.get(row["expected"],row["expected"])

def gpu_snapshot(row):
    sample=row.get("gpu_mib_after")
    if sample is None:
        return 0
    if isinstance(sample,list):
        return sum(sample)
    return sum(map(int,str(sample).split()))

def summary(rows):
    targets=[r for r in rows if r["expected"]=="target"]
    negatives=[r for r in rows if r["expected"]!="target"]
    stats=dict(calls=len(rows),correct=sum(map(correct,rows)),target_total=len(targets),target_hits=sum(map(correct,targets)),
        negatives=len(negatives),negative_correct=sum(map(correct,negatives)),
        absent_total=sum(r["expected"]=="not_found" for r in negatives),
        ambiguous_total=sum(r["expected"]=="ambiguous" for r in negatives),
        missing_proposals=sum(r.get("proposal") is None for r in rows),
        absent_rejected=sum(correct(r) for r in negatives if r["expected"]=="not_found"),
        ambiguous_rejected=sum(correct(r) for r in negatives if r["expected"]=="ambiguous"),
        false_targets=sum((r.get("proposal") or {}).get("status")=="target" for r in negatives),
        failures=sum("error" in r for r in rows),
        input_tokens=sum(r.get("input_tokens") or 0 for r in rows),
        output_tokens=sum(r.get("output_tokens") or 0 for r in rows))
    times=sorted(r["perception_ms"] for r in rows if not r.get("cold") and "perception_ms" in r)
    stats["warm_p95_ms"]=times[(len(times)*95+99)//100-1] if times else None
    stats["cold_ms"]=[r.get("perception_ms") for r in rows if r.get("cold")]
    stats["first_case_ms"]=rows[0].get("perception_ms") if rows else None
    stats["peak_cuda_mib"]=max((r.get("peak_cuda_bytes",0) for r in rows),default=0)/2**20 or None
    stats["peak_rss_mib"]=max((r.get("peak_rss_kib",0) for r in rows),default=0)/1024 or None
    stats["peak_working_set_mib"]=max((r.get("peak_working_set_bytes",0) for r in rows),default=0)/2**20 or None
    stats["gpu_mib_after_max"]=max(map(gpu_snapshot,rows),default=0) or None
    return stats

def index(rows,crop):
    return {r["case"]:r for r in rows if bool(r["crop"])==crop}

def replay(local,remote,*,use_crop=True):
    lf,lc,rf=(index(local,False),index(local,True),index(remote,False))
    if not (lf.keys()==lc.keys()==rf.keys()):
        raise ValueError("comparison needs complete paired runs")
    policy=[]
    for key in sorted(lf):
        a,b,c=lf[key],lc[key],rf[key]
        same=all(a[k]==c[k] for k in ("query","layout","expected","size","box"))
        if not same:
            raise ValueError("different full-frame research inputs")
        point_a,point_b=a.get("pixel"),b.get("pixel")
        offset=b.get("crop_offset")
        if offset is None:
            offset={"audio":[35,75],"files":[46,120],"editor":[245,417],"menu":[89,140]}[a["layout"]]
            offset=[n*a["scale"] for n in offset]
        # Agreement is an evidence filter, never click authority. Route any
        # disagreement or abstention to full-context remote review.
        accept=bool((a.get("proposal") or {}).get("status")=="target" and point_a is not None)
        if use_crop:
            accept=bool(accept and (b.get("proposal") or {}).get("status")=="target" and
                        point_b is not None and
                        max(abs(x-y-o) for x,y,o in zip(point_a,point_b,offset))<=12)
        stages=[a,b] if use_crop else [a]
        if not accept:
            stages.append(c)
        out=dict(a if accept else c)
        for metric in ("perception_ms","input_tokens","output_tokens"):
            out[metric]=sum(r.get(metric) or 0 for r in stages)
        out["cold"]=any(r.get("cold") for r in stages)
        out["remote_calls"]=int(not accept)
        policy.append(out)
    return {**summary(policy),"remote_calls":sum(r["remote_calls"] for r in policy),
            "local_calls":(2 if use_crop else 1)*len(policy)}

def main(paths):
    groups=defaultdict(list)
    for path in paths:
        for row in read(path):
            if "case" in row:groups[(path,row.get("model",""),bool(row["crop"]))].append(row)
    for (path,model,crop),rows in groups.items():
        print(json.dumps({"file":path,"model":model,"crop":crop,**summary(rows)}))

if __name__=="__main__":
    if len(sys.argv)==4 and sys.argv[1] in ("--replay","--replay-single"):
        rows=lambda p:[r for r in read(p) if "case" in r]
        print(json.dumps(replay(rows(sys.argv[2]),rows(sys.argv[3]),use_crop=sys.argv[1]=="--replay")))
    else:
        main(sys.argv[1:])
