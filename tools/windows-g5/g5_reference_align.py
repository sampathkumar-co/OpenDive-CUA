"""Causal acoustic reference alignment candidate, no stop authority."""
import numpy as np
from g5_session import HOP,SR
class Align:
    def __init__(self):
        self.maxlag=4096
        self.window=1024
        self.render=np.zeros(self.maxlag+self.window,np.float32)
        self.mic=np.zeros(self.window,np.float32)
        self.blocks=0
        self.lag=0
        self.proposal=None
        self.agreement=0
    def feed(self,render,mic):
        if render.shape!=(HOP,) or mic.shape!=(HOP,) or not np.all(np.isfinite(render)) or not np.all(np.isfinite(mic)):
            raise ValueError("invalid audio hop")
        self.render[:-HOP]=self.render[HOP:]
        self.render[-HOP:]=render
        self.mic[:-HOP]=self.mic[HOP:]
        self.mic[-HOP:]=mic
        self.blocks+=1
        # Every 64 ms estimate delay from past-only normalized correlation.
        # Fixed confidence and two consecutive agreements; weak or ambiguous
        # near-end speech must not immediately steer the reference.
        if self.blocks%8==0 and self.blocks>=8:
            y=self.mic.astype(np.float64);x=self.render.astype(np.float64)
            energy=np.cumsum(np.r_[0.,x*x])
            norm=np.sqrt(np.maximum(energy[self.window:]-energy[:-self.window],1e-12)*max(float(y@y),1e-12))
            scores=np.abs(np.correlate(x,y,"valid"))/norm
            index=int(np.argmax(scores))
            candidate=self.maxlag-index
            peak=float(scores[index])
            mask=np.abs(np.arange(len(scores))-index)>32
            runner=float(np.max(scores[mask]))
            if peak>=.6 and peak-runner>=.08 and float(y@y)>1e-6:
                if self.proposal is not None and abs(candidate-self.proposal)<=16:self.agreement+=1
                else:self.agreement=1
                self.proposal=candidate
                if self.agreement>=2:self.lag=candidate
            else:self.proposal=None;self.agreement=0
        end=len(self.render)-self.lag
        return self.render[end-HOP:end].copy()
