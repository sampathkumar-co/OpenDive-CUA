"""Preflight of the actual model, stream and local recognizer; no physical devices."""
import sys
import unittest
from pathlib import Path
import numpy as np
from g57_dtln import DTLN
from g5_session import Session,HOP,SR

MODEL=Path(sys.argv.pop(1))
VOSK=Path(sys.argv.pop(1))
class Runtime(unittest.TestCase):
    def test_stream_equals_batch(self):
        model=DTLN(MODEL)
        rng=np.random.default_rng(14)
        r=rng.normal(0,.03,HOP*40).astype(np.float32)
        m=(r*.5+rng.normal(0,.02,len(r))).astype(np.float32)
        batch=model.apply(r,m)
        stream=model.stream()
        actual=np.concatenate([stream.feed(r[i:i+HOP],m[i:i+HOP]) for i in range(0,len(r),HOP)])
        np.testing.assert_array_equal(batch,actual)
    def test_actual_local_decoder_silence(self):
        import vosk
        vosk.SetLogLevel(-1)
        rec=vosk.KaldiRecognizer(vosk.Model(str(VOSK)),SR)
        events=[]
        model=DTLN(MODEL)
        zero=np.zeros(HOP,np.float32)
        s=Session(model.stream(),rec,zero,events.append)
        for i in range(250):
            stamp=10+i*HOP/SR
            s.feed(stamp-.02,stamp,zero,s.render())
        self.assertEqual(events,[])
        s.stop()
        self.assertEqual(events,['STOP'])
if __name__=='__main__': unittest.main(verbosity=2)
