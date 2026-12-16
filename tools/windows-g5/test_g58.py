import unittest
import numpy as np
from pathlib import Path
from g57_dtln import DTLN
from g51_vad import Silero
from g58 import summarize
import sys

MODEL=Path(sys.argv.pop(1))
class Diagnostic(unittest.TestCase):
    def test_incomplete_rejected(self):
        with self.assertRaises(ValueError): summarize([])
    def test_neural_vad_reset_and_prefix(self):
        model=DTLN(MODEL)
        vad=Silero()
        rng=np.random.default_rng(582)
        silence=np.zeros(4096,np.float32)
        signal=rng.normal(0,.04,4096).astype(np.float32)
        clean=model.apply(silence,signal)
        self.assertIsNone(vad(silence))
        first=vad(clean)
        self.assertIsNone(vad(silence))
        self.assertEqual(first,vad(clean))
        np.testing.assert_allclose(clean[:2048],model.apply(silence[:2048],signal[:2048]),atol=1e-6)
        hit=vad(clean[:2048])
        self.assertEqual(hit,first if first is not None and first<=2048 else None)

if __name__=="__main__": unittest.main()
