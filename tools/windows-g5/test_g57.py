import sys
import unittest
import time
import statistics
import json
import numpy as np
from pathlib import Path
from g57_dtln import DTLN
from g57_timing import HopTiming

MODEL = Path(sys.argv.pop(1))
class Neural(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.model = DTLN(MODEL)
    def test_prefix_and_reset(self):
        rng=np.random.default_rng(124)
        render=rng.normal(0,.05,4096).astype(np.float32)
        mic=(render*.4+rng.normal(0,.02,4096)).astype(np.float32)
        full=self.model.apply(render,mic)
        prefix=self.model.apply(render[:2048],mic[:2048])
        np.testing.assert_allclose(full[:2048],prefix,atol=1e-6,rtol=1e-5)
        np.testing.assert_allclose(full,self.model.apply(render,mic),atol=1e-6,rtol=1e-5)
    def test_cpu_smoke(self):
        rng=np.random.default_rng(729)
        render=rng.normal(0,.05,32000).astype(np.float32)
        mic=render*.4+rng.normal(0,.02,32000).astype(np.float32)
        elapsed=[]
        per_trial=[]
        for _ in range(5):
            timing=HopTiming()
            start=time.perf_counter()
            out=self.model.apply(render,mic,timing=timing)
            elapsed.append(time.perf_counter()-start)
            stats=timing.summary()
            self.assertEqual(stats['hops'],250)
            per_trial.append(stats)
            self.assertTrue(np.all(np.isfinite(out)))
        print("G57_CPU_SMOKE "+json.dumps(dict(
            scope="synthetic_cpu_inference_not_accuracy",
            audio_seconds=2,trials=5,seconds=elapsed,per_hop=per_trial,
            median_rtf=statistics.median(elapsed)/2,
            max_rtf=max(elapsed)/2)),flush=True)
    def test_shape_finite(self):
        silence=np.zeros(2048,np.float32)
        y=self.model.apply(silence,silence)
        self.assertEqual(y.shape,silence.shape)
        self.assertTrue(np.all(np.isfinite(y)))
        with self.assertRaises(ValueError):
            self.model.apply(silence[:-1],silence)

if __name__=="__main__":
    unittest.main()
