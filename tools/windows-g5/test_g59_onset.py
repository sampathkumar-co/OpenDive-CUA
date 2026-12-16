import unittest
import numpy as np
from g59_onset import detect, FRAME, Onset

class Tests(unittest.TestCase):
    def test_scale_invariance(self):
        r=np.random.default_rng(59)
        x=r.normal(0,.003,FRAME*20)
        x[FRAME*10:]*=4
        hits=[detect(x*s) for s in (.1,1,10)]
        self.assertEqual(hits,[FRAME*13]*3)
    def test_prefix(self):
        x=np.tile(np.sin(np.arange(FRAME)*.25)*.003,20)
        x[FRAME*10:]*=4
        hit=detect(x)
        self.assertEqual(hit,FRAME*13)
        self.assertIsNone(detect(x[:hit-FRAME]))
        self.assertEqual(detect(x[:hit]),hit)
    def test_no_transient(self):
        x=np.tile(np.sin(np.arange(FRAME)*.25)*.003,20)
        x[FRAME*10:FRAME*11]*=10
        self.assertIsNone(detect(x))
    def test_noise_and_silence(self):
        self.assertIsNone(detect(np.zeros(FRAME*50)))
        self.assertIsNone(detect(np.random.default_rng(36).normal(0,.005,FRAME*200)))
    def test_invalid(self):
        for block in (np.zeros(FRAME-1),np.full(FRAME,np.nan)):
            with self.assertRaises(ValueError): Onset().feed(block)
    def test_startup_limitation_is_explicit(self):
        # A constant voiced signal from the first frame is not separable from
        # the initial noise envelope by this method. Preserve that limitation.
        self.assertIsNone(detect(np.tile(np.sin(np.arange(FRAME)*.25)*.1,20)))

if __name__=='__main__': unittest.main(verbosity=2)
