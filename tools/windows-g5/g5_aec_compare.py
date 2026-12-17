"""Paired causal echo cancellation ablation: fixed prior input hashes.
Test only. Fixed filters, no sweep or selection of individual successes.
"""
import argparse,collections,hashlib,json,time
from pathlib import Path
import numpy as np
from g5_interrupt_candidate import CASES,ROOMS,build,stats
from g57_dtln import DTLN
from g5_session import HOP
from g51_vad import Silero
from g5_linear_aec import LinearAEC

def main():
 p=argparse.ArgumentParser()
 for k in ("model","fixtures","reference","output"):p.add_argument(k,type=Path)
 a=p.parse_args()
 prior={(r["voice"],r["room"],r["kind"],r["index"]):r for r in map(json.loads,(a.reference/"trials.jsonl").read_text().splitlines())}
 assert len(prior)==72
 a.output.mkdir(exist_ok=False,parents=True)
 model=DTLN(a.model);vad=Silero()
 assert (a.reference/"model.sha256").read_text().strip()==vad.sha
 rows=[]
 with (a.output/"trials.jsonl").open("x") as log:
  for voice in range(3):
   for room in ROOMS:
    for kind,index in CASES:
     render,mic,onset,end=build(a.fixtures,voice,kind,index,room)
     old=prior[voice,room,kind,index]
     digest=hashlib.sha256(mic.tobytes()).hexdigest()
     assert digest==old["input_sha256"] and onset==old["onset"]
     arm={};outputs={}
     for name in ("linear","linear_dtln"):
      start=time.perf_counter_ns()
      linear=LinearAEC();stream=model.stream() if name=="linear_dtln" else None
      signal=np.empty_like(mic)
      for i in range(0,len(mic),HOP):
       ref=render[i:i+HOP];clean=linear.feed(ref,mic[i:i+HOP])
       signal[i:i+HOP]=stream.feed(ref,clean) if stream else clean
      cpu=(time.perf_counter_ns()-start)/1e6
      hit=vad(signal);arm[name]={"hit":hit,"status":stats(hit,onset,kind!="echo_only"),"aec_cpu_ms":cpu}
     arm["dtln"]=old["arms"]["dtln"]["silero"]
     row=dict(voice=voice,room=room,kind=kind,index=index,onset=onset,input_sha256=digest,arms=arm)
     rows.append(row);print(json.dumps(row),file=log,flush=True)
 assert len(rows)==72
 summary={"scope":"generated PCM onset proposals, no STOP authority","trials":len(rows),"arms":{}}
 for arm in ("dtln","linear","linear_dtln"):
  summary["arms"][arm]={}
  for group in ("all",)+ROOMS:
   for category in ("stop","other_speech","echo_only"):
    chosen=[r for r in rows if (group=="all" or r["room"]==group) and (r["kind"]==category or category=="other_speech" and r["kind"] not in ("stop","echo_only"))]
    summary["arms"][arm][group+"_"+category]=dict(collections.Counter(r["arms"][arm]["status"] for r in chosen))
 (a.output/"summary.json").write_text(json.dumps(summary,indent=2))
 print("G5_AEC_COMPARE "+json.dumps(summary),flush=True)
if __name__=="__main__":main()
