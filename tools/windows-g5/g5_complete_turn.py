"""Correctness-first, explicit complete-turn speech candidate.
Local model only. No endpoint timer decides meaning. No execution authority.
"""
import numpy as np
from g5_session import SR,TERMINAL

MAX_SECONDS=15

def normalize(text):
    if not isinstance(text,str) or any(ord(c)<32 or ord(c)>126 for c in text):
        return ""
    # Remove one conventional sentence terminator, not internal punctuation.
    t=" ".join(text.strip().lower().split())
    if t.endswith((".", "!", "?")):t=t[:-1].rstrip()
    return t if 0<len(t)<=120 else ""

def proposal(text,command_delivered):
    t=normalize(text)
    if not t:return None
    if t in TERMINAL:return "STOP"
    if command_delivered:return None
    return "TEXT "+t

class Review:
    """A reviewed complete turn may be emitted exactly once by a UI click.
    STOP button is a separate immediate trusted local user action.
    """
    def __init__(self,emit):
        self.emit=emit
        self.delivered=False
        self.stopped=False
        self.pending=None
    def stage(self,text):
        if self.stopped:return None
        self.pending=proposal(text,self.delivered)
        return self.pending
    def discard(self):self.pending=None
    def confirm(self):
        if self.stopped or self.pending is None:return False
        p=self.pending;self.pending=None
        if p=="STOP":self.stop()
        elif not self.delivered:
            self.delivered=True;self.emit(p)
        else:return False
        return True
    def stop(self):
        self.pending=None
        if not self.stopped:
            self.stopped=True;self.emit("STOP")

def validate_pcm(signal):
    if signal.ndim!=1 or not 0<len(signal)<=MAX_SECONDS*SR or not np.all(np.isfinite(signal)):
        raise ValueError("invalid bounded turn audio")
    if np.max(np.abs(signal))>1.001:raise ValueError("audio outside range")

def whisper_text(model,signal):
    validate_pcm(signal)
    # No command-conditioned prompt, vocabulary or known answer.
    segments,_=model.transcribe(signal,language="en",beam_size=5,temperature=0,
        condition_on_previous_text=False,vad_filter=True,
        vad_parameters={"min_silence_duration_ms":500},without_timestamps=True)
    text=" ".join(s.text.strip() for s in segments)
    return normalize(text)
