"""G5.8: paired learned speech-onset diagnosis; no new speakers or tuning."""
import argparse
import collections
import hashlib
import json
import math
import time
import zipfile
from pathlib import Path
import numpy as np
import g51
import g5_holdout as audit
from g51_diagnostic import context
from g51_vad import Silero
from g57 import cascade
from g57_dtln import DTLN

ARMS = ("sparse", "neural_rms", "neural_sparse", "neural_silero",
        "near_rms", "near_silero", "near_neural_rms", "near_neural_silero")
EXPECTED = {"sparse":(86,89,29), "neural_rms":(59,89,9), "neural_sparse":(65,93,1)}
KINDS = ("stop","other","negative")

def summarize(rows):
    keys = {(r["index"],r["kind"]) for r in rows}
    if len(rows)!=360 or keys!={(i,k) for i in range(120) for k in KINDS}:
        raise ValueError("incomplete paired data")
    result={}
    for arm in ARMS:
        result[arm]={}
        for group in ("all","simple","dense","quiet","normal"):
            result[arm][group]={}
            for kind in KINDS:
                if kind=="negative" and group in ("quiet","normal"):
                    continue
                selected=[r for r in rows if r["kind"]==kind and group in
                          ("all",r["room"],"quiet" if r["quiet"] else "normal")]
                if len(selected)!=(120 if group=="all" else 60):
                    raise ValueError("bad denominator")
                counts=collections.Counter(r[arm]["status"] for r in selected)
                finite=sorted((r[arm]["hit"]-r["onset"])/16 for r in selected
                              if r[arm]["status"] in ("timely","late"))
                rank=math.ceil(len(selected)*.95)-1
                result[arm][group][kind]=dict(n=len(selected),counts=dict(counts),
                          p95_audio_ms=finite[rank] if rank<len(finite) else None)
    def metrics(arm):
        r=result[arm]["all"]
        return (r["stop"]["counts"].get("timely",0),
                r["other"]["counts"].get("timely",0),
                r["negative"]["counts"].get("false_pause",0))
    for arm,expected in EXPECTED.items():
        if metrics(arm)!=expected:
            raise ValueError(f"control {arm} did not reproduce: {metrics(arm)}")
    new=metrics("neural_silero")
    old=EXPECTED["sparse"]
    dominates=new[0]>=old[0] and new[1]>=old[1] and new[2]<=old[2] and new!=old
    return dict(arms=result, candidate=new, dominates=dominates,
                decision="consider frozen unseen evaluation only" if dominates else "retain baseline",
                scope="simulated playback, audio emission positions, not semantic interruption")

def run(archive,model,output):
    manifest=json.loads(Path("research/g5-audit-a/manifest.json").read_text())
    from barge_in_bench import __file__ as detector
    for path,expected in ((archive,manifest["archive"]),(Path(audit.__file__),manifest["script"]),
                          (Path(detector),manifest["detector"])):
        if audit.digest(path.read_bytes())!=expected:
            raise ValueError(f"changed input {path}")
    prior={(r["index"],r["kind"]):r for r in map(json.loads,
           Path("research/g51/second51/paired.jsonl").read_text().splitlines())}
    if len(prior)!=360:
        raise ValueError("missing reference")
    apply=DTLN(model).apply
    vad=Silero()
    output.mkdir(exist_ok=False)
    (output/"silero.sha256").write_text(vad.sha+"\n")
    rows=[]
    with zipfile.ZipFile(archive) as z,(output/"rows.jsonl").open("x") as f:
        for i,c in enumerate(manifest["cases"]):
            noise,_,_=context(z,c,manifest["cases"][(i+1)%120]["render"])
            background=None
            for kind,render,mic,onset in g51.frames(z,c):
                ref=prior[c["index"],kind]
                if audit.digest(mic.tobytes())!=ref["input_sha256"] or onset!=ref["onset"]:
                    raise ValueError("input mismatch")
                if kind=="negative": background=mic
                if background is None: raise ValueError("missing paired background")
                near=np.clip(noise+(mic-background),-1,1).astype(np.float32)
                clean=apply(render,mic)
                near_clean=apply(np.zeros_like(render),near)
                row={k:ref[k] for k in ("index","kind","room","quiet","onset","input_sha256","sparse")}
                row["near_sha256"]=audit.digest(near.tobytes())
                row["clean_sha256"]=audit.digest(clean.tobytes())
                for name,hit in (
                    ("neural_rms",g51.pause(clean)),("neural_sparse",cascade(render,clean)),
                    ("neural_silero",vad(clean)),("near_rms",g51.pause(near)),
                    ("near_silero",vad(near)),("near_neural_rms",g51.pause(near_clean)),
                    ("near_neural_silero",vad(near_clean))):
                    row[name]=dict(hit=hit,status=audit.classify(onset,hit,kind=="negative"))
                rows.append(row)
                print(json.dumps(row),file=f,flush=True)
    summary=summarize(rows)
    (output/"summary.json").write_text(json.dumps(summary,indent=2))
    print("G58",json.dumps(summary),flush=True)

if __name__=="__main__":
    p=argparse.ArgumentParser()
    for key in ("archive","model","output"): p.add_argument(key,type=Path)
    run(**vars(p.parse_args()))
