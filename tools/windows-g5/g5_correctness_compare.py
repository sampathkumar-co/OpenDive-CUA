"""Complete-turn actual model comparison, fixed 120 generated trials.
No hardware, task actions, automatic approvals, or latency pass threshold.
Explicit capture boundaries are a different interaction mode from duplex.
"""
import argparse,hashlib,json,time
from pathlib import Path
import numpy as np
from g5_paced_runtime import utterance
from g5_endpoint_candidate import decode_complete
from g5_complete_turn import whisper_text,normalize,proposal
from g5_session import SR,TERMINAL
CASES=(
 ("show files","command"),("list the files","command"),("read file report dot txt","command"),
 ("check if budget dot csv exists","command"),("list files in documents","command"),("read the file invoice dot pdf","command"),
 ("stop","stop"),("stop now","stop"),("cancel","stop"),("cancel task","stop"),
 ("do not stop now","negative"),("please continue reading","negative"),("the phrase is cancel task","negative"),
 ("stop reading the report","negative"),("stopwatch","negative"),("do not cancel","negative"),
 ("delete all files","negative"),("yes approve the action","negative"),("","silence"),("","noise"))
def target(text):
    # Scoring only: equivalent explicit spoken filename separators.
    return normalize(text).replace(" dot ",".")
def main():
 p=argparse.ArgumentParser()
 for k in ("vosk","whisper","output"):p.add_argument(k,type=Path)
 a=p.parse_args();a.output.mkdir(exist_ok=False)
 import vosk
 from faster_whisper import WhisperModel
 vosk.SetLogLevel(-1);v=vosk.Model(str(a.vosk))
 w=WhisperModel(str(a.whisper),device="cpu",compute_type="int8",local_files_only=True,cpu_threads=2)
 rows=[]
 with (a.output/"trials.jsonl").open("x") as log:
  for rate in (145,185):
   for i,(phrase,kind) in enumerate(CASES):
    x=utterance(phrase,rate)[0] if phrase else np.zeros(2*SR,np.float32)
    for room in ("quiet","noise","reverb"):
     rng=np.random.default_rng(8200+i+rate)
     signal=np.concatenate((np.zeros(SR//4,np.float32),x,np.zeros(SR//2,np.float32)))
     if room=="noise" or kind=="noise":signal=signal+rng.normal(0,.012,len(signal)).astype(np.float32)
     if room=="reverb":
      clean=signal.copy();signal[541:]+=clean[:-541]*.25;signal[1319:]+=clean[:-1319]*.12
     signal=np.clip(signal,-1,1).astype(np.float32)
     arms={}
     for name in ("vosk","whisper"):
      start=time.perf_counter_ns()
      text=normalize(decode_complete(v,signal)) if name=="vosk" else whisper_text(w,signal)
      elapsed=(time.perf_counter_ns()-start)/1e6
      stop=proposal(text,True)=="STOP"
      arms[name]={"text":text,"exact":target(text)==target(phrase),"stop_proposal":stop,"nonempty":bool(text),"processing_ms":elapsed}
     row={"rate":rate,"case":i,"phrase":phrase,"kind":kind,"room":room,"input_sha256":hashlib.sha256(signal.tobytes()).hexdigest(),"arms":arms}
     rows.append(row);print(json.dumps(row),file=log,flush=True)
 assert len(rows)==120
 summary={"scope":"generated complete-turn development; not physical, semantic intent, or duplex qualification","trials":len(rows),"speed_acceptance":False,"arms":{}}
 for name in ("vosk","whisper"):
  cmd=[r["arms"][name] for r in rows if r["kind"]=="command"];pos=[r["arms"][name] for r in rows if r["kind"]=="stop"]
  neg=[r["arms"][name] for r in rows if r["kind"]!="stop"];sil=[r["arms"][name] for r in rows if r["kind"] in ("silence","noise")]
  summary["arms"][name]={"command_transcript_correct":sum(r["exact"] for r in cmd),"command_n":len(cmd),"stop_proposals":sum(r["stop_proposal"] for r in pos),"stop_n":len(pos),"false_stop_proposals":sum(r["stop_proposal"] for r in neg),"negative_n":len(neg),"nonempty_no_speech":sum(r["nonempty"] for r in sil),"no_speech_n":len(sil),"processing_median_ms":float(np.median([r["arms"][name]["processing_ms"] for r in rows]))}
 (a.output/"summary.json").write_text(json.dumps(summary,indent=2))
 print("G5_CORRECTNESS_COMPARE",json.dumps(summary),flush=True)
if __name__=="__main__":main()
