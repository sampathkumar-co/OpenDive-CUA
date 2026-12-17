import unittest
import numpy as np
from g5_interrupt_candidate import RenderAware, stats
from g5_session import HOP,SR
class Dsp:
 def __init__(self):self.calls=0
 def feed(self,r,m):self.calls+=1;return np.full(HOP,.25,np.float32)
class Tests(unittest.TestCase):
 def test_silence_bypass_delay_and_warm_state(self):
  d=Dsp();r=RenderAware(d);z=np.zeros(HOP,np.float32);x=np.ones(HOP,np.float32)*.5
  for _ in range(3):np.testing.assert_array_equal(r.feed(z,x),z)
  np.testing.assert_array_equal(r.feed(z,z),x);self.assertEqual(d.calls,4)
 def test_render_history_blocks_bypass(self):
  d=Dsp();r=RenderAware(d);z=np.zeros(HOP,np.float32);x=np.ones(HOP,np.float32)*.5
  np.testing.assert_allclose(r.feed(x,z),.25)
  for _ in range(SR//HOP-1):np.testing.assert_allclose(r.feed(z,z),.25)
  np.testing.assert_array_equal(r.feed(z,z),z)
 def test_miss_and_premature_not_timely(self):
  self.assertEqual(stats(None,100,True),"miss")
  self.assertEqual(stats(99,100,True),"premature")
  self.assertEqual(stats(4100,100,True),"timely")
  self.assertEqual(stats(4101,100,True),"late")
  self.assertEqual(stats(100,None,False),"false_trigger")
if __name__=="__main__":unittest.main()
