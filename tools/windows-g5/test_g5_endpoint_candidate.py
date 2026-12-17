import unittest
import numpy as np
from g5_endpoint_candidate import Endpoint,FRAME,START,TRAIL,MAX_FRAMES
Z=np.zeros(FRAME,np.float32);V=np.ones(FRAME,np.float32)*.1
def score(x):return 1. if x[0] else 0.
class Tests(unittest.TestCase):
 def test_causal_endpoint_with_preroll(self):
    e=Endpoint(score)
    for x in [Z]*4+[V]*8+[Z]*(TRAIL-1):self.assertIsNone(e.feed(x))
    pos,signal=e.feed(Z)
    self.assertEqual(pos,(4+8+TRAIL)*FRAME)
    self.assertEqual(len(signal),pos)
    self.assertEqual(np.count_nonzero(signal),8*FRAME)
 def test_short_pause_not_endpoint(self):
    e=Endpoint(score)
    for x in [V]*5+[Z]*(TRAIL-1)+[V]*5+[Z]*(TRAIL-1):self.assertIsNone(e.feed(x))
    self.assertIsNotNone(e.feed(Z))
 def test_no_eof_or_noise_endpoint(self):
    e=Endpoint(score)
    for x in [Z]*10+[V]+[Z]*10:self.assertIsNone(e.feed(x))
    for x in [V]*20:self.assertIsNone(e.feed(x))
 def test_overlong_rejects_tail(self):
    e=Endpoint(score)
    for x in [V]*(MAX_FRAMES+20)+[Z]*TRAIL:self.assertIsNone(e.feed(x))
    self.assertEqual(e.rejected,1)
    for x in [V]*5+[Z]*(TRAIL-1):self.assertIsNone(e.feed(x))
    self.assertIsNotNone(e.feed(Z))
 def test_invalid_frame(self):
    with self.assertRaises(ValueError):Endpoint(score).feed(np.zeros(3))
if __name__=="__main__":unittest.main()
