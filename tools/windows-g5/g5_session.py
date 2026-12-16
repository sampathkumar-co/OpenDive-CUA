"""Bounded device-independent duplex session; no audio or text persistence."""
import json
import threading
import numpy as np

SR, HOP = 16000, 128
TERMINAL = frozenset(('stop', 'stop now', 'stop opendive', 'cancel task', 'cancel'))

class Reference:
    """One-second render history on the PortAudio stream clock."""
    def __init__(self):
        self.epoch = None
        self.end = 0
        self.data = np.empty(0, np.float32)
    def append(self, stamp, block):
        if not np.isfinite(stamp) or stamp <= 0 or block.shape != (HOP,):
            raise ValueError('invalid render timestamp/block')
        if self.epoch is None:
            self.epoch = stamp
        # Snap sub-2-ms jitter to the continuous render clock. Refuse gaps/drift.
        pos = round((stamp-self.epoch)*SR)
        if abs(pos-self.end) > 32:
            raise RuntimeError('render clock discontinuity')
        self.data = np.concatenate((self.data,block))[-SR:]
        self.end += HOP
    def capture(self, stamp):
        if self.epoch is None or not np.isfinite(stamp) or stamp <= 0:
            raise ValueError('invalid capture timestamp')
        start = round((stamp-self.epoch)*SR)
        end = start+HOP
        oldest = self.end-len(self.data)
        if end > self.end or (oldest>0 and start<oldest):
            raise RuntimeError('reference unavailable')
        result = np.zeros(HOP,np.float32)
        if end > 0:
            offset = max(0,start)
            result[offset-start:] = self.data[offset-oldest:end-oldest]
        return result

class Session:
    """One command, exact final STOP only, no resume; broker validates intent."""
    def __init__(self, dsp, recognizer, reply, emit):
        if reply.ndim != 1 or not 0 < len(reply) <= 5*SR or not np.all(np.isfinite(reply)):
            raise ValueError('invalid local response')
        self.dsp, self.recognizer, self.reply, self.emit = dsp, recognizer, reply, emit
        self.ref = Reference()
        self.lock = threading.Lock()
        self.stopped = threading.Event()
        self.delivered = False
        self.offset = None
    def stop(self):
        with self.lock:
            if not self.stopped.is_set():
                self.stopped.set()
                self.emit('STOP')
    def render(self):
        result = np.zeros(HOP,np.float32)
        with self.lock:
            if self.stopped.is_set() or self.offset is None:
                return result
            n = min(HOP,len(self.reply)-self.offset)
            result[:n] = self.reply[self.offset:self.offset+n]
            self.offset += n
        return result
    def feed(self, adc, dac, microphone, output):
        if self.stopped.is_set(): return
        self.ref.append(dac,output)
        cleaned = self.dsp.feed(self.ref.capture(adc),microphone)
        if cleaned.shape != (HOP,) or not np.all(np.isfinite(cleaned)):
            raise RuntimeError('invalid DSP output')
        pcm = (np.clip(cleaned,-1,1)*32767).astype('<i2').tobytes()
        if not self.recognizer.AcceptWaveform(pcm): return
        text = json.loads(self.recognizer.Result())['text'].strip().lower()
        if text in TERMINAL:
            self.stop(); return
        if not text: return
        with self.lock:
            if self.stopped.is_set() or self.delivered: return
            if not text.isascii() or len(text)>120 or any(not 32<=ord(c)<=126 for c in text):
                raise ValueError('invalid transcript')
            self.emit('TEXT '+text)
            self.delivered=True
            self.offset=0
