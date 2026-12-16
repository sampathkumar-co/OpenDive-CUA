import unittest
import numpy as np
from pathlib import Path
from g56 import load_linear
import g51

class Linear(unittest.TestCase):
    def test_units_and_causality(self):
        apply=load_linear(Path("g56.so"))
        ref=np.zeros(16000,np.float32)
        speech=(.10*np.sin(2*np.pi*440*np.arange(16000)/16000)).astype(np.float32)
        full,tap=apply(ref,speech)
        np.testing.assert_allclose(full,g51.load_filter(Path("g51.so"))(ref,speech),atol=1e-6,rtol=1e-5)
        rms=float(np.sqrt(np.mean(tap[8000:]**2)))
        self.assertGreater(rms,.005)
        self.assertLess(rms,.3)
        a,b=apply(ref[:8000],speech[:8000])
        np.testing.assert_allclose(a,full[:8000],atol=1e-6)
        np.testing.assert_allclose(b,tap[:8000],atol=1e-6)
        with self.assertRaises(ValueError):
            apply(ref[:-1],speech)
    def test_silence(self):
        apply=load_linear(Path("g56.so"))
        zero=np.zeros(3200,np.float32)
        _,tap=apply(zero,zero)
        self.assertLess(float(np.max(np.abs(tap))),.001)
if __name__=="__main__":
    unittest.main()
