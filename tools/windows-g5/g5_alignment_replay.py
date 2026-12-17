"""Fixed paired causal alignment diagnostic on retired public corpus."""
import argparse,collections,hashlib,json,time,zipfile
from pathlib import Path
import numpy as np
import g51,g5_holdout as audit
from g57_dtln import DTLN
from g51_vad import Silero
from g5_reference_align import Align
from g5_session import HOP
def main():
 p=argparse.ArgumentParser()
 for k in ("archive","model","output"):p.add_argument(k,type=Path)
 a=p.parse_args();m=json.loads(Path("research/g5-audit-a/manifest.json").read_text())
 assert audit.digest(a.archive.read_bytes())==m["archive"]
 assert audit.digest(Path(audit.__file__).read_bytes())==m["script"]
 a.output.mkdir(exist_ok=False);rows=[];model=DTLN(a.model);vad=Silero()
 (a.output/"silero.sha256").write_text(vad.sha+"\n")
 with zipfile.ZipFile(a.archive) as z,(a.output/"trials.jsonl").open("x") as log:
  for case in m["cases"]:
   for kind,render,mic,onset in g51.frames(z,case):
    arms={}
    for name in ("baseline","aligned"):
     start=time.perf_counter_ns();s=model.stream();f=Align();clean=np.empty_like(mic)
     for i in range(0,len(mic),HOP):
      r=render[i:i+HOP];near=mic[i:i+HOP]
      clean[i:i+HOP]=s.feed(f.feed(r,near) if name=="aligned" else r,near)
     hit=vad(clean)
     arms[name]={"hit":hit,"status":audit.classify(onset,hit,kind=="negative"),"cpu_ms":(time.perf_counter_ns()-start)/1e6,"last_lag":f.lag}
    row={"index":case["index"],"room":case["room"],"kind":kind,"onset":onset,"input_sha256":hashlib.sha256(mic.tobytes()).hexdigest(),"arms":arms}
    rows.append(row);print(json.dumps(row),file=log,flush=True)
 assert len(rows)==360 and len({(r["index"],r["kind"]) for r in rows})==360
 summary={"scope":"retired public corpus; onset only, not qualification","trials":len(rows),"arms":{}}
 for arm in ("baseline","aligned"):
  summary["arms"][arm]={kind:dict(collections.Counter(r["arms"][arm]["status"] for r in rows if r["kind"]==kind)) for kind in ("negative","stop","other")}
 (a.output/"summary.json").write_text(json.dumps(summary,indent=2))
 print("G5_ALIGNMENT",json.dumps(summary),flush=True)
if __name__=="__main__":main()
