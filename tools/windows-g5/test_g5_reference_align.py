import unittest
import numpy as np
from g5_reference_align import Align
from g5_session import HOP
class Tests(unittest.TestCase):
 def test_unknown_delay(self):
  rng=np.random.default_rng(218);r=rng.normal(0,.1,HOP*80).astype(np.float32);m=np.zeros_like(r)
  delay=1733;m[delay:]=r[:-delay]*.4
  f=Align();o=np.concatenate([f.feed(r[i:i+HOP],m[i:i+HOP]) for i in range(0,len(r),HOP)])
  self.assertEqual(f.lag,delay);np.testing.assert_allclose(o[-HOP:],r[-delay-HOP:-delay])
 def test_unrelated_speech_does_not_steer(self):
  rng=np.random.default_rng(31);f=Align()
  for _ in range(60):f.feed(rng.normal(0,.1,HOP).astype(np.float32),rng.normal(0,.1,HOP).astype(np.float32))
  self.assertEqual(f.lag,0)
 def test_silence(self):
  f=Align()
  for _ in range(20):np.testing.assert_array_equal(f.feed(np.zeros(HOP,np.float32),np.zeros(HOP,np.float32)),np.zeros(HOP))
if __name__=="__main__":unittest.main()
