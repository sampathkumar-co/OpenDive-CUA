import unittest
import numpy as np
from g51_diagnostic import transfer, speex_filter, N

class Diagnostic(unittest.TestCase):
    def test_known_delay(self):
        x=np.random.default_rng(4).normal(0,.05,N)
        x[-320:]=0
        r=transfer(x,.5*np.roll(x,320))
        self.assertEqual(r['lag_ms'],20)
        self.assertAlmostEqual(r['gain_db'],-6.02,places=2)
        self.assertEqual(r['similarity'],1)

    def test_reset_prefix_and_silence(self):
        run=speex_filter()
        x=np.random.default_rng(5).normal(0,.04,N).astype(np.float32)
        y=np.roll(x,380)*.5
        a=run(x,y)
        self.assertFalse(np.array_equal(a,y))
        np.testing.assert_array_equal(a,run(x,y))
        np.testing.assert_array_equal(a[:16000],run(x[:16000],y[:16000]))
        np.testing.assert_array_equal(run(x*0,y*0),y*0)

if __name__=='__main__':
    unittest.main()
