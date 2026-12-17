"""Actual local Vosk/Silero comparison on generated speech, no microphone.
Same base phrases as previous comparison plus compound pause stress controls.
Wall processing and sample-clock latency are separate. No stop authority.
"""
import argparse,hashlib,json,math,time
from pathlib import Path
import numpy as np
from g5_endpoint_candidate import Endpoint,SileroStream,FRAME,decode_complete
from g5_streaming_asr_compare import PHRASES,normalize
from g5_paced_runtime import utterance
from g5_session import SR,TERMINAL
from g51_vad import Silero
from g57_dtln import DTLN
def cases():
 for rate in (145,185):
  for phrase in PHRASES:
   x,onset,end=utterance(phrase,rate)
   yield phrase,rate,0,x,onset,end
  # Deliberate internal silence: must not silently count split STOP as correct.
  for prefix,suffix in (("do not","stop now"),("stop","reading"),("the phrase is","cancel task")):
   a,onset,_=utterance(prefix,rate);b,_,end=utterance(suffix,rate)
   for gap in (120,360):
    x=np.concatenate((a,np.zeros(gap*16,np.float32),b))
    yield prefix+" "+suffix,rate,gap,x,onset,len(a)+gap*16+end

def run(asr,vad,signal,mode):
 import vosk
 events=[];cpu=0;rejected=0
 if mode=="default":r=vosk.KaldiRecognizer(asr,SR)
 else:e=Endpoint(SileroStream(vad))
 for i in range(0,len(signal),FRAME):
  block=signal[i:i+FRAME];start=time.perf_counter_ns()
  if mode=="default":
   pcm=(np.clip(block,-1,1)*32767).astype("<i2").tobytes()
   if r.AcceptWaveform(pcm):
    text=normalize(json.loads(r.Result())["text"])
    if text:events.append(dict(text=text,position=i+FRAME))
  else:
   item=e.feed(block)
   if item is not None:
    pos,segment=item;text=decode_complete(asr,segment)
    if text:events.append(dict(text=text,position=pos))
  cpu+=time.perf_counter_ns()-start
 if mode!="default":rejected=e.rejected
 return events,cpu/1e6,rejected

def main():
 p=argparse.ArgumentParser()
 for key in ("model","vosk","output"):p.add_argument(key,type=Path)
 a=p.parse_args();a.output.mkdir(exist_ok=False)
 import vosk
 vosk.SetLogLevel(-1);asr=vosk.Model(str(a.vosk));vad=Silero();model=DTLN(a.model)
 rows=[]
 with (a.output/"trials.jsonl").open("x") as log:
  for phrase,rate,gap,x,onset,end in cases():
   for room in ("quiet","echo"):
    raw=np.concatenate((np.zeros(SR,np.float32),x,np.zeros(3*SR,np.float32)))
    raw=np.pad(raw,(0,(-len(raw))%FRAME));on=onset+SR;off=end+SR
    if room=="echo":
     reply,_,_=utterance("Review the requested operation before proceeding",145)
     render=np.resize(reply,len(raw))*.25
     mic=raw*.6;mic[768:]+=render[:-768]*.35
     mic+=np.random.default_rng(371).normal(0,.002,len(raw)).astype(np.float32)
     signal=model.apply(render,np.clip(mic,-1,1).astype(np.float32))
    else:signal=raw
    arms={}
    for mode in ("default","vad_endpoint"):
     events,cpu,rejected=run(asr,vad,signal,mode)
     text=" ".join(e["text"] for e in events);stop=next((e["position"] for e in events if e["text"] in TERMINAL),None)
     latency=(events[-1]["position"]-off)/16 if events else None
     arms[mode]=dict(events=events,exact=text==phrase,full_utterance=len(events)==1 and text==phrase,
       endpoint_after_end_ms=latency,stop_onset_ms=None if stop is None else (stop-on)/16,
       stop_before_end=stop is not None and stop<off,cpu_ms=cpu,rejected=rejected)
    row=dict(phrase=phrase,rate=rate,internal_gap_ms=gap,room=room,stop_expected=phrase in TERMINAL,
      input_sha256=hashlib.sha256(signal.tobytes()).hexdigest(),arms=arms)
    rows.append(row);print(json.dumps(row),file=log,flush=True)
 assert len(rows)==80
 summary={"scope":"generated PCM development, no live audio or authority","trials":len(rows),"arms":{}}
 for mode in ("default","vad_endpoint"):
  summary["arms"][mode]={}
  for room in ("all","quiet","echo"):
   selected=[r for r in rows if room=="all" or r["room"]==room]
   pos=[r["arms"][mode] for r in selected if r["stop_expected"]];neg=[r["arms"][mode] for r in selected if not r["stop_expected"]]
   normal=[r["arms"][mode] for r in selected if not r["stop_expected"] and not r["internal_gap_ms"]]
   times=sorted(v["endpoint_after_end_ms"] if v["full_utterance"] and v["endpoint_after_end_ms"] is not None and v["endpoint_after_end_ms"]>=0 else math.inf for v in normal)
   p95=times[math.ceil(.95*len(times))-1]
   summary["arms"][mode][room]=dict(exact=sum(r["arms"][mode]["exact"] for r in selected),planned=len(selected),
     normal_full_within_800=sum(v["full_utterance"] and v["endpoint_after_end_ms"] is not None and 0<=v["endpoint_after_end_ms"]<=800 for v in normal),
     normal_n=len(normal),normal_p95_ms=p95 if math.isfinite(p95) else None,stop_confirmed=sum(v["stop_onset_ms"] is not None for v in pos),
     stop_n=len(pos),stop_within_250=sum(v["stop_onset_ms"] is not None and 0<=v["stop_onset_ms"]<=250 for v in pos),
     false_stop=sum(v["stop_onset_ms"] is not None for v in neg),premature_stop=sum(v["stop_before_end"] for v in pos+neg))
 (a.output/"summary.json").write_text(json.dumps(summary,indent=2,allow_nan=False))
 print("G5_ENDPOINT_COMPARE",json.dumps(summary,allow_nan=False),flush=True)
if __name__=="__main__":main()
