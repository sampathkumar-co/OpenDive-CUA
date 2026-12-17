import unittest
import numpy as np
from g5_linear_aec import LinearAEC
from g5_session import HOP
class Tests(unittest.TestCase):
 def test_silent_render_preserves_near(self):
    f=LinearAEC();x=np.linspace(-.1,.1,HOP,dtype=np.float32)
    np.testing.assert_array_equal(f.feed(np.zeros_like(x),x),x)
 def test_unknown_multipath(self):
    rng=np.random.default_rng(700);x=rng.normal(0,.1,128*512).astype(np.float32)
    y=np.zeros_like(x)
    for delay,gain in ((313,.4),(1271,-.2),(2879,.12)):
      y[delay:]+=gain*x[:-delay]
    f=LinearAEC();r=np.concatenate([f.feed(x[i:i+HOP],y[i:i+HOP]) for i in range(0,len(x),HOP)])
    self.assertLess(np.mean(r[-8192:]**2),.25*np.mean(y[-8192:]**2))
 def test_input_validation(self):
    f=LinearAEC()
    with self.assertRaises(ValueError):f.feed(np.zeros(1),np.zeros(HOP))
if __name__=="__main__":unittest.main()
