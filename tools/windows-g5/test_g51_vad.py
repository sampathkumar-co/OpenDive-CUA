from g51_vad import Silero, rtc_vad
import numpy as np
import unittest


class Vad(unittest.TestCase):
    def test_reset_and_silence(self):
        silent = np.zeros(32000, np.float32)
        noisy = np.random.default_rng(43).normal(0,.08,32000).astype(np.float32)
        for detector in (Silero(), rtc_vad):
            self.assertIsNone(detector(silent))
            first = detector(noisy)
            self.assertIsNone(detector(silent))
            self.assertEqual(first, detector(noisy))


if __name__ == '__main__':
    unittest.main()
