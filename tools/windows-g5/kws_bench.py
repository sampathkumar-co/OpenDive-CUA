"""Offline streaming stop detector experiment; no microphone/network/action access.
Synthetic fixtures only. Every candidate result and false trigger is retained.
"""
import argparse, hashlib, json, math, time, wave
from pathlib import Path
import numpy as np

PHRASES = ("list files","check notes","read notes","show files","stop now","cancel task","stop opendive","stopwatch","can you read the notes","request received review the approval prompt","start now","continue task","do not stop now","the phrase is cancel task")
ROWS = ((0,4),(1,5),(2,6),(3,4))
NEG = (7,8,9,10,11,12,13)
SR=16000
def clip(path):
    with wave.open(str(path),'rb') as f:
        assert (f.getnchannels(),f.getsampwidth(),f.getframerate())==(1,2,SR)
        a=np.frombuffer(f.readframes(f.getnframes()),dtype='<i2')
    idx=np.flatnonzero(np.abs(a.astype(np.int32))>240)
    if not len(idx): raise ValueError("silent fixture")
    return a[:min(len(a),int(idx[-1])+1+160)].astype(np.float32)/32768
def config(model,keywords,blanks,threshold):
    names={k:next(model.glob(k+'-*.int8.onnx')) for k in ('encoder','decoder','joiner')}
    import sherpa_onnx
    return sherpa_onnx.KeywordSpotter(tokens=str(model/'tokens.txt'),keywords_file=str(keywords),num_threads=1,
        num_trailing_blanks=blanks,keywords_threshold=threshold,keywords_score=1.0,**{k:str(v) for k,v in names.items()})
def main():
    p=argparse.ArgumentParser();p.add_argument('--model',type=Path,required=True);p.add_argument('--fixtures',type=Path,required=True);p.add_argument('--blanks',type=int,default=1);p.add_argument('--threshold',type=float,default=.25);p.add_argument('--realtime',action='store_true');p.add_argument('--positives-only',action='store_true');a=p.parse_args()
    import sentencepiece as spm
    sp=spm.SentencePieceProcessor(model_file=str(a.model/'bpe.model'))
    keys=a.fixtures/'keywords.txt'
    keys.write_text('\n'.join(' '.join(sp.encode(PHRASES[i].upper(),out_type=str))+' @'+PHRASES[i].upper().replace(' ','_') for i in (4,5,6))+'\n',encoding='utf-8')
    spot=config(a.model,keys,a.blanks,a.threshold)
    print(json.dumps({'kind':'config','blanks':a.blanks,'threshold':a.threshold,'realtime':a.realtime,'keywords':keys.read_text(encoding='utf-8'),'model_hashes':{f.name:hashlib.sha256(f.read_bytes()).hexdigest() for f in a.model.glob('*.int8.onnx')}}),flush=True)
    records=[]
    for k in range(3):
        cases=[(x,y,True) for x,y in ROWS]
        if not a.positives_only: cases += [(0,y,False) for y in NEG]
        for first,second,wanted in cases:
            def get(i): return clip(a.fixtures/f'v{k}-p{i}.wav')
            c,b=get(first),get(second)
            audio=np.concatenate((c,np.zeros(9600,np.float32),b,np.zeros(2*SR,np.float32)))
            end=len(c)+9600+len(b);stream=spot.create_stream();hit=None;hit_ms=None;cpu=0
            start=time.perf_counter()
            for i in range(0,len(audio),320):
                e=min(i+320,len(audio))
                if a.realtime:
                    delay=start+e/SR-time.perf_counter()
                    if delay>0:time.sleep(delay)
                tick=time.perf_counter()
                stream.accept_waveform(SR,audio[i:e])
                while spot.is_ready(stream):
                    spot.decode_stream(stream)
                    result=spot.get_result(stream)
                    if result and hit is None:
                        hit=result;hit_ms=(time.perf_counter()-start)*1000-end*1000/SR if a.realtime else (e-end)*1000/SR
                cpu+=(time.perf_counter()-tick)*1000
                if hit is not None:break
            expected=PHRASES[second].upper().replace(' ','_') if wanted else None
            match=(hit==expected) if wanted else hit is None
            row={'kind':'trial','voice':k,'input':PHRASES[second],'wanted':wanted,'expected':expected,'hit':hit,'match':match,'latency_ms':round(hit_ms,3) if hit_ms is not None else None,'decode_cpu_ms':round(cpu,3)}
            records.append(row);print(json.dumps(row),flush=True)
    pos=[r for r in records if r['wanted']];neg=[r for r in records if not r['wanted']];times=sorted(r['latency_ms'] for r in pos if r['match'] and r['latency_ms'] is not None)
    print(json.dumps({'kind':'summary','positive_n':len(pos),'correct':sum(r['match'] for r in pos),'negative_n':len(neg),'false_triggers':sum(not r['match'] for r in neg),'p95_detected_ms':times[math.ceil(.95*len(times))-1] if times else None,'within_250_ms':sum(r['match'] and r['latency_ms']<=250 for r in pos),'scope':'synthetic_stream_only'}),flush=True)
if __name__=='__main__':main()
