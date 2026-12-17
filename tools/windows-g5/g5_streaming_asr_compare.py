"""Compare unrestricted Vosk and Zipformer streaming on fresh generated PCM.
No partial-text cancellation authority or EOF flush. Not human or intent scores.
"""
import argparse,hashlib,json,time
from pathlib import Path
import numpy as np
from g5_paced_runtime import utterance
from g5_session import SR,TERMINAL
PHRASES=("open the quarterly report","find the latest invoice","show the downloads folder","read the project notes","check if budget exists","list recent documents","stop now","cancel task","stop","cancel","do not stop now","the phrase is cancel task","continue reading","stopwatch")
def normalize(t):return " ".join(t.lower().strip().strip(".,!?").split())
def main():
 p=argparse.ArgumentParser()
 for k in ("vosk","zipformer","output"):p.add_argument(k,type=Path)
 a=p.parse_args();a.output.mkdir(exist_ok=False)
 import vosk,sherpa_onnx
 vosk.SetLogLevel(-1);v=vosk.Model(str(a.vosk))
 root=a.zipformer
 enc=root/"encoder-epoch-99-avg-1-chunk-16-left-128.int8.onnx"
 dec=root/"decoder-epoch-99-avg-1-chunk-16-left-128.onnx"
 join=root/"joiner-epoch-99-avg-1-chunk-16-left-128.int8.onnx"
 tok=root/"tokens.txt"
 z=sherpa_onnx.OnlineRecognizer.from_transducer(tokens=str(tok),encoder=str(enc),decoder=str(dec),joiner=str(join),num_threads=1,sample_rate=SR,feature_dim=80,enable_endpoint_detection=True,rule1_min_trailing_silence=2.4,rule2_min_trailing_silence=1.2,rule3_min_utterance_length=20,decoding_method="greedy_search")
 (a.output/"models.json").write_text(json.dumps({p.name:hashlib.sha256(p.read_bytes()).hexdigest() for p in (enc,dec,join,tok)},indent=2))
 rows=[]
 with (a.output/"trials.jsonl").open("x") as log:
  for rate in (145,185):
   for phrase in PHRASES:
    x,onset,end=utterance(phrase,rate)
    signal=np.concatenate((np.zeros(SR//2,np.float32),x,np.zeros(3*SR,np.float32)))
    onset+=SR//2;end+=SR//2
    arms={}
    for name in ("vosk","zipformer"):
     rec=vosk.KaldiRecognizer(v,SR) if name=="vosk" else z.create_stream()
     finals=[];partial=None;cpu=0
     for i in range(0,len(signal),320):
      chunk=signal[i:i+320];pos=i+len(chunk);tick=time.perf_counter_ns()
      if name=="vosk":
       endpoint=rec.AcceptWaveform((np.clip(chunk,-1,1)*32767).astype("<i2").tobytes())
       text=normalize(json.loads(rec.Result() if endpoint else rec.PartialResult())["text" if endpoint else "partial"])
      else:
       rec.accept_waveform(SR,chunk)
       while z.is_ready(rec):z.decode_stream(rec)
       endpoint=z.is_endpoint(rec);text=normalize(z.get_result(rec))
       if endpoint:z.reset(rec)
      if text in TERMINAL and partial is None:partial=pos
      if endpoint and text:finals.append({"text":text,"position":pos})
      cpu+=time.perf_counter_ns()-tick
     joined=" ".join(r["text"] for r in finals)
     confirmed=next((r["position"] for r in finals if r["text"] in TERMINAL),None)
     arms[name]={"finals":finals,"exact":joined==phrase,"stop_partial":partial,"stop_final":confirmed,"stop_final_onset_ms":None if confirmed is None else (confirmed-onset)/16,"cpu_ms":cpu/1e6}
    row={"rate":rate,"phrase":phrase,"stop_expected":phrase in TERMINAL,"input_sha256":hashlib.sha256(signal.tobytes()).hexdigest(),"arms":arms}
    rows.append(row);print(json.dumps(row),file=log,flush=True)
 summary={"scope":"fresh generated speech only; no physical or intent qualification","trials":len(rows),"arms":{}}
 for name in ("vosk","zipformer"):
  pos=[r["arms"][name] for r in rows if r["stop_expected"]];neg=[r["arms"][name] for r in rows if not r["stop_expected"]]
  summary["arms"][name]={"exact_transcripts":sum(r["arms"][name]["exact"] for r in rows),"stop_trials":len(pos),"confirmed":sum(r["stop_final"] is not None for r in pos),"within_250_ms":sum(r["stop_final_onset_ms"] is not None and 0<=r["stop_final_onset_ms"]<=250 for r in pos),"false_confirmations":sum(r["stop_final"] is not None for r in neg)}
 (a.output/"summary.json").write_text(json.dumps(summary,indent=2))
 print("G5_ASR_COMPARE",json.dumps(summary),flush=True)
if __name__=="__main__":main()
