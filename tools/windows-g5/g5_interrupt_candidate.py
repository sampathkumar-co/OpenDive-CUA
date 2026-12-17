"""Experimental paired interruption paths. Generated audio only.
No microphone, authority to stop a task, network, or automatic resume.
All timing is causal audio emission position; not hardware qualification.
"""
import argparse, hashlib, json, math, time
from pathlib import Path
import numpy as np
from g57_dtln import DTLN
from g5_session import HOP, SR, TERMINAL
from g59_onset import Onset, FRAME
from kws_bench import PHRASES, clip

# Fixed registered terminal utterances plus an unknown alternative; unknown
# utterances must not be forced to match a command. Still proposal-only.
GRAMMAR=sorted(TERMINAL)+["[unk]"]
# Cover quiet, simple playback and multipath playback. Same clips in all arms.
CASES=(("stop",4),("stop",5),("stop",6),("ordinary",8),
       ("ordinary",10),("negated",12),("quoted",13),("echo_only",None))
ROOMS=("quiet","simple","dense")

class RenderAware:
    """Keep AEC recurrent state warm, bypass it only on silent render history.
    One second of exact silence is required, not a tuned speech threshold.
    Match the 384-sample causal DTLN delay on the bypass path.
    """
    def __init__(self,dsp):
        self.dsp=dsp
        self.age=SR
        self.delay=np.zeros(3*HOP,np.float32)
    def feed(self,render,mic):
        if render.shape!=(HOP,) or mic.shape!=(HOP,) or not np.all(np.isfinite(render)) or not np.all(np.isfinite(mic)):
            raise ValueError("invalid input")
        clean=self.dsp.feed(render,mic)
        if np.any(render!=0):self.age=0
        else:self.age=min(SR,self.age+HOP)
        raw=self.delay[:HOP].copy()
        self.delay=np.concatenate((self.delay[HOP:],mic))
        return raw if self.age>=SR else clean

def decode(asr, signal, grammar=False):
    import vosk
    recognizer=vosk.KaldiRecognizer(asr,SR,json.dumps(GRAMMAR)) if grammar else vosk.KaldiRecognizer(asr,SR)
    first_partial=None;first_final=None;finals=[];cpu=0
    for i in range(0,len(signal),HOP):
        pcm=(np.clip(signal[i:i+HOP],-1,1)*32767).astype("<i2").tobytes()
        tick=time.perf_counter_ns()
        if recognizer.AcceptWaveform(pcm):
            text=json.loads(recognizer.Result())["text"].strip().lower()
            if text:finals.append(text)
            if text in TERMINAL and first_final is None:first_final=i+HOP
        else:
            text=json.loads(recognizer.PartialResult())["partial"].strip().lower()
            if text in TERMINAL and first_partial is None:first_partial=i+HOP
        cpu+=time.perf_counter_ns()-tick
    # Never flush EOF to manufacture a timely detection.
    return dict(partial=first_partial,final=first_final,finals=finals,cpu_ms=cpu/1e6)

def pause(signal):
    detector=Onset()
    for i in range(0,len(signal)//FRAME*FRAME,FRAME):
        if detector.feed(signal[i:i+FRAME]):return i+FRAME
    return None

def stats(hit,onset,wanted):
    if not wanted:return "false_trigger" if hit is not None else "quiet"
    if hit is None:return "miss"
    if hit<onset:return "premature"
    return "timely" if hit-onset<=SR//4 else "late"

def build(fixtures,voice,kind,index,room):
    render=np.zeros(6*SR,np.float32)
    if room!="quiet":
        r=clip(fixtures/f"v{voice}-p9.wav")
        render[:]=np.resize(r,len(render))*.35
    rng=np.random.default_rng(8301+voice)
    mic=rng.normal(0,.001 if room!="dense" else .006,len(render)).astype(np.float32)
    if room=="simple":mic[6*HOP:]+=render[:-6*HOP]*.35
    if room=="dense":
        for lag,gain in ((512,.35),(1307,-.18),(2083,.12)):
            mic[lag:]+=render[:-lag]*gain
    onset=None;end=None
    if index is not None:
        speech=clip(fixtures/f"v{voice}-p{index}.wav")
        audible=np.flatnonzero(np.abs(speech)>.01)
        if not len(audible):raise ValueError("silent fixture")
        start=SR*2
        if start+len(speech)>len(mic):raise ValueError("fixture exceeds budget")
        mic[start:start+len(speech)]+=speech*.6
        onset=start+int(audible[0]);end=start+int(audible[-1])+1
    return render,np.clip(mic,-1,1),onset,end

def main():
    p=argparse.ArgumentParser()
    for key in ("model","vosk","fixtures","output"):p.add_argument(key,type=Path)
    a=p.parse_args()
    import vosk
    vosk.SetLogLevel(-1)
    asr=vosk.Model(str(a.vosk));model=DTLN(a.model)
    a.output.mkdir(exist_ok=False,parents=True)
    hashes={p.name:hashlib.sha256(p.read_bytes()).hexdigest() for p in sorted(a.fixtures.glob("v?-p*.wav"))}
    if len(hashes)!=42:raise ValueError("expected all 42 archived generated clips")
    (a.output/"fixture_hashes.json").write_text(json.dumps(hashes,indent=2))
    rows=[]
    with (a.output/"trials.jsonl").open("x") as log:
        for voice in range(3):
            for room in ROOMS:
                for kind,index in CASES:
                    render,mic,onset,end=build(a.fixtures,voice,kind,index,room)
                    clean=np.empty_like(mic);hybrid=np.empty_like(mic)
                    stream=model.stream();candidate=RenderAware(stream)
                    # One DTLN invocation per hop; paired cleaned and hybrid
                    # use identical model output. Hybrid branch uses silence
                    # history only, never an oracle speech/echo label.
                    class Tap:
                        def feed(self,ref,near):
                            self.last=stream.feed(ref,near);return self.last
                    tap=Tap();candidate.dsp=tap
                    for i in range(0,len(mic),HOP):
                        hybrid[i:i+HOP]=candidate.feed(render[i:i+HOP],mic[i:i+HOP])
                        clean[i:i+HOP]=tap.last
                    arms={}
                    for name,signal in (("raw",mic),("dtln",clean),("hybrid",hybrid)):
                        hit=pause(signal)
                        arm={"pause":hit,"pause_status":stats(hit,onset,kind!="echo_only")}
                        for grammar in (False,True):
                            result=decode(asr,signal,grammar)
                            for stage in ("partial","final"):
                                result[stage+"_status"]=stats(result[stage],onset,kind=="stop")
                            arm["grammar" if grammar else "general"]=result
                        arms[name]=arm
                    row=dict(voice=voice,room=room,kind=kind,phrase=None if index is None else PHRASES[index],onset=onset,end=end,arms=arms,
                             input_sha256=hashlib.sha256(mic.tobytes()).hexdigest())
                    rows.append(row);print(json.dumps(row),file=log,flush=True)
    summary={"scope":"generated PCM development only; proposals are not STOP authority","trials":len(rows),"arms":{}}
    assert len(rows)==3*len(ROOMS)*len(CASES)
    from collections import Counter
    for name in ("raw","dtln","hybrid"):
        summary["arms"][name]={"pause":dict(Counter(r["arms"][name]["pause_status"] for r in rows))}
        for decoder in ("general","grammar"):
            summary["arms"][name][decoder]={}
            for stage in ("partial","final"):
                summary["arms"][name][decoder][stage]=dict(Counter(r["arms"][name][decoder][stage+"_status"] for r in rows))
    (a.output/"summary.json").write_text(json.dumps(summary,indent=2))
    print("G5_INTERRUPT_CANDIDATE "+json.dumps(summary),flush=True)
if __name__=="__main__":main()
