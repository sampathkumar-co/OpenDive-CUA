import json
import unittest
import numpy as np
from g5_session import Reference, Session, HOP, SR

Z=np.zeros(HOP,np.float32)
class Dsp:
    def feed(self, reference, mic): return mic
class Rec:
    def __init__(self, items): self.items=iter(items); self.text=''
    def AcceptWaveform(self, pcm): self.text=next(self.items,''); return bool(self.text)
    def Result(self): return json.dumps({'text':self.text})

class Tests(unittest.TestCase):
    def test_reference_clock(self):
        r=Reference(); a=np.arange(HOP,dtype=np.float32); b=a+HOP
        r.append(10,a); r.append(10+HOP/SR,b)
        np.testing.assert_array_equal(r.capture(10+64/SR),np.arange(64,192,dtype=np.float32))
        np.testing.assert_array_equal(r.capture(10-64/SR),np.r_[Z[:64],a[:64]])
        with self.assertRaises(RuntimeError): r.append(10.1,Z)
    def test_expiry(self):
        r=Reference()
        for i in range(130): r.append(10+i*HOP/SR,Z)
        self.assertEqual(len(r.data),SR)
        with self.assertRaises(RuntimeError): r.capture(10)
    def test_command_reply_stop(self):
        events=[]; s=Session(Dsp(),Rec(['read notes.txt','do not stop','stop','list files']),np.ones(HOP*2,np.float32)*.1,events.append)
        for i in range(4):
            t=10+i*HOP/SR; output=s.render()
            if i==0 or i==3: np.testing.assert_array_equal(output,Z)
            else: np.testing.assert_allclose(output,.1)
            s.feed(t-.02,t,Z,output)
        s.stop(); self.assertEqual(events,['TEXT read notes.txt','STOP'])
        np.testing.assert_array_equal(s.render(),Z)
    def test_stop_before_command(self):
        events=[]; s=Session(Dsp(),Rec(['stop','list files']),Z,events.append)
        s.feed(10,10,Z,Z); s.feed(10.008,10.008,Z,Z)
        self.assertEqual(events,['STOP'])
    def test_invalid_text(self):
        s=Session(Dsp(),Rec(['a\nb']),Z,lambda x:None)
        with self.assertRaises(ValueError): s.feed(10,10,Z,Z)
    def test_clock_missing_future(self):
        r=Reference();r.append(10,Z)
        with self.assertRaises(RuntimeError): r.capture(10.008)
if __name__=='__main__': unittest.main(verbosity=2)
