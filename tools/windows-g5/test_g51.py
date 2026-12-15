import unittest
import numpy as np
from g51 import pause, load_filter, Path

class Audio(unittest.TestCase):
    def test_original_pause_condition(self):
        hot = np.full(320, .02, np.float32)
        self.assertIsNone(pause(np.r_[hot, hot, hot*0, hot]))
        self.assertEqual(pause(np.tile(hot, 3)), 960)

    def test_device_free_native(self):
        apply = load_filter(Path('g51.so'))
        rng = np.random.default_rng(159)
        render = rng.normal(0,.08,16000).astype(np.float32)
        capture = np.roll(render,640)*.4
        first = apply(render, capture)
        other = apply(render, capture)
        np.testing.assert_allclose(first,other,atol=1e-6)
        self.assertTrue(np.all(np.isfinite(first)))
        self.assertFalse(np.array_equal(first,capture))
        with self.assertRaises(ValueError):
            apply(render[:-1],capture)
        # Future packets may not alter preceding output.
        prefix = apply(render[:8000],capture[:8000])
        np.testing.assert_allclose(first[:8000],prefix,atol=1e-6)

if __name__=='__main__':
    unittest.main()
