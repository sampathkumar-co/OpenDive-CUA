"""Experimental bounded utterance endpoint detector; no task authority.
Uses a causal VAD stream and a complete utterance decoder. No oracle times.
Early endpoints are proposals only; silence does not prove semantic STOP.
"""
from collections import deque
import json
import numpy as np

FRAME=512
START=2
TRAIL=6
PREROLL=8
MAX_FRAMES=250
class Endpoint:
    def __init__(self, score):
        self.score=score
        self.history=deque(maxlen=PREROLL)
        self.active=None
        self.run=0
        self.silent=0
        self.position=0
        self.rejected=0
        self.lockout=False
    def feed(self,block):
        if block.shape!=(FRAME,) or not np.all(np.isfinite(block)):
            raise ValueError("invalid VAD frame")
        self.position+=FRAME
        p=float(self.score(block))
        if not np.isfinite(p) or not 0<=p<=1:
            raise ValueError("invalid VAD score")
        voiced=p>=.5
        if self.lockout:
            self.silent=0 if voiced else self.silent+1
            if self.silent>=TRAIL:self.lockout=False;self.silent=0
            return None
        if self.active is None:
            self.history.append(block.copy())
            self.run=self.run+1 if voiced else 0
            if self.run>=START:
                self.active=list(self.history);self.history.clear()
                self.silent=0
            return None
        self.active.append(block.copy())
        self.silent=0 if voiced else self.silent+1
        if len(self.active)>MAX_FRAMES:
            # An overlong utterance must not be split into executable fragments.
            self.rejected+=1;self.active=None;self.history.clear();self.run=0
            self.silent=0;self.lockout=True
            return None
        if self.silent<TRAIL:return None
        signal=np.concatenate(self.active)
        self.active=None;self.history.clear();self.run=0;self.silent=0
        return self.position,signal

class SileroStream:
    def __init__(self,model):
        self.model=model
        self.state=np.zeros((2,1,128),np.float32)
        self.context=np.zeros(64,np.float32)
    def __call__(self,block):
        x=np.concatenate((self.context,block))[None,:]
        p,self.state=self.model.session.run(None,dict(input=x,state=self.state,sr=np.array(16000,dtype=np.int64)))
        self.context=block[-64:].copy()
        return float(p.item())

def decode_complete(asr,signal):
    import vosk
    from g5_session import SR
    rec=vosk.KaldiRecognizer(asr,SR)
    parts=[]
    for i in range(0,len(signal),FRAME):
        pcm=(np.clip(signal[i:i+FRAME],-1,1)*32767).astype("<i2").tobytes()
        if rec.AcceptWaveform(pcm):
            parts.append(json.loads(rec.Result())["text"])
    # Flush only at a causal VAD boundary, never at benchmark EOF.
    parts.append(json.loads(rec.FinalResult())["text"])
    return " ".join(" ".join(parts).lower().split())
