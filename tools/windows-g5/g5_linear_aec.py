"""Experimental causal partitioned frequency-domain normalized LMS echo filter.
No fixture delays, onset labels, target vocabulary or lookahead. No authority.
One 256 ms filter spans unknown room impulse responses; 8 ms blocks.
"""
import numpy as np
from g5_session import HOP

class LinearAEC:
    def __init__(self):
        self.parts=32
        self.weights=np.zeros((self.parts,HOP+1),np.complex64)
        self.history=np.zeros_like(self.weights)
        self.previous=np.zeros(HOP,np.float32)
        self.power=np.zeros(HOP+1,np.float32)
    def feed(self,render,mic):
        if render.shape!=(HOP,) or mic.shape!=(HOP,) or not np.all(np.isfinite(render)) or not np.all(np.isfinite(mic)):
            raise ValueError("invalid audio block")
        x=np.fft.rfft(np.concatenate((self.previous,render))).astype(np.complex64)
        self.previous=render.copy()
        self.history[1:]=self.history[:-1].copy()
        self.history[0]=x
        predicted=np.fft.irfft(np.sum(self.weights*self.history,axis=0),n=2*HOP)[HOP:]
        error=(mic-predicted).astype(np.float32)
        power=np.sum(np.abs(self.history)**2,axis=0)
        self.power=.8*self.power+.2*power
        # Normalized gradient, constrained to causal FIR partitions. Fixed
        # regularization limits adaptation to bins with render energy.
        if np.mean(power)>1e-5:
            e=np.fft.rfft(np.concatenate((np.zeros(HOP,np.float32),error)))
            gradient=np.conj(self.history)*e/(self.power+.01)
            update=np.fft.irfft(gradient,n=2*HOP,axis=-1)
            update[:,HOP:]=0
            self.weights+=.2*np.fft.rfft(update,axis=-1).astype(np.complex64)
        if not np.all(np.isfinite(self.weights)) or not np.all(np.isfinite(error)):
            raise RuntimeError("adaptive filter diverged")
        return error
