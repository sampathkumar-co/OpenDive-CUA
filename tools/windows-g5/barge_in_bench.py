"""Experimental fail-closed speech-onset gate. Synthetic aligned playback only.
A pause request is not a recognized STOP. No automatic resume and no computer actions.
"""
import argparse, json, math, time
from pathlib import Path
import numpy as np
from kws_bench import clip, ROWS, SR
FRAME=320 # 20 ms
HISTORY=SR//5 # 200 ms render reference
class PauseGate:
    def __init__(self):
        self.run=0
        self.latched=False
    def feed(self, frame, ref):
        # Reference holds past render samples plus current frame; only causal delays.
        # Fit one delayed scalar echo path; no future audio or known fixture delay.
        windows=np.lib.stride_tricks.sliding_window_view(ref,FRAME)[::16]
        energy=np.einsum('ij,ij->i',windows,windows)
        corr=windows@frame
        gain=np.clip(corr/np.maximum(energy,1e-7),0,1.5)
        scores=2*gain*corr-gain*gain*energy
        j=int(np.argmax(scores))
        residual=frame-gain[j]*windows[j]
        rms=float(np.sqrt(np.mean(residual*residual)))
        if rms>=.018:self.run+=1
        else:self.run=0
        if self.run>=3:self.latched=True
        return self.latched,rms

def main():
    p=argparse.ArgumentParser();p.add_argument('--fixtures',required=True,type=Path);p.add_argument('--stress',action='store_true');a=p.parse_args()
    rng=np.random.default_rng(55151215)
    results=[]
    for k in range(3):
        for j,(first,stop) in enumerate(ROWS):
            voice=clip(a.fixtures/f'v{k}-p{stop}.wav')
            ordinary=clip(a.fixtures/f'v{k}-p8.wav')
            reply=clip(a.fixtures/f'v{k}-p9.wav')
            delay=(40,100,160)[(j+k)%3]*16+(7 if a.stress else 0)
            gain=(.25,.5,.8)[(j+2*k)%3]
            onset=SR//2
            for mode in ('stop','echo_only','ordinary'):
                speech=voice if mode=='stop' else ordinary if mode=='ordinary' else np.zeros(len(voice),np.float32)
                n=max(len(reply)+delay,onset+len(speech))+SR//2
                n=math.ceil(n/FRAME)*FRAME
                render=np.zeros(n,np.float32);render[:len(reply)]=reply
                mic=rng.normal(0,.008 if a.stress else .002,n).astype(np.float32)
                mic[delay:delay+len(reply)]+=reply*gain
                if a.stress:
                    echo2=delay+387
                    size=min(len(reply),n-echo2)
                    mic[echo2:echo2+size]+=reply[:size]*gain*.6
                mic[onset:onset+len(speech)]+=speech*.7
                ref=np.pad(render,(HISTORY,0))
                gate=PauseGate();det=None;cpu=[];max_rms=0
                # Arm from the beginning of output; do not ignore echo before onset.
                for i in range(0,n,FRAME):
                    t=time.perf_counter()
                    hit,rms=gate.feed(mic[i:i+FRAME],ref[i:i+HISTORY+FRAME])
                    cpu.append((time.perf_counter()-t)*1000);max_rms=max(max_rms,rms)
                    if hit:det=(i+FRAME)/SR*1000;break
                active=np.flatnonzero(np.abs(speech)>.018/.7)
                actual_onset=(onset+int(active[0]))/SR*1000 if len(active) else None
                lag=det-actual_onset if det is not None and actual_onset is not None else None
                correct=(det is None) if mode=='echo_only' else (lag is not None and 0<=lag<=250)
                row={'kind':'trial','voice':k,'case':j,'mode':mode,'delay_ms':delay/16,'echo_gain':gain,'pause_ms':det,'speech_onset_ms':actual_onset,'onset_to_pause_ms':round(lag,3) if lag is not None else None,'correct':correct,'max_cpu_ms':round(max(cpu),3)}
                results.append(row);print(json.dumps(row),flush=True)
    for mode in ('stop','echo_only','ordinary'):
        r=[x for x in results if x['mode']==mode];lags=sorted(x['onset_to_pause_ms'] for x in r if x['correct'] and x['onset_to_pause_ms'] is not None)
        print(json.dumps({'kind':'summary','mode':mode,'n':len(r),'correct':sum(x['correct'] for x in r),'p95_onset_to_pause_ms':lags[math.ceil(.95*len(lags))-1] if lags else None,'scope':'multipath_synthetic_echo_simulation_no_worker_integration' if a.stress else 'single_path_synthetic_echo_simulation_no_worker_integration'}),flush=True)
if __name__=='__main__':main()
