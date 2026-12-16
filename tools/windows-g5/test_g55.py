import unittest
import numpy as np
from g55 import cascade, summarize

class Cascade(unittest.TestCase):
    def test_silence_and_alignment(self):
        silence = np.zeros(3200,np.float32)
        self.assertIsNone(cascade(silence,silence))
        with self.assertRaises(ValueError):
            cascade(silence[:-1],silence)
    def test_causal_prefix(self):
        ref = np.zeros(3200,np.float32)
        speech = np.ones(3200,np.float32)*.04
        self.assertEqual(cascade(ref,speech),960)
        self.assertEqual(cascade(ref[:960],speech[:960]),960)
        speech[960:] = 0
        self.assertEqual(cascade(ref,speech),960)
    def test_missing_data_rejected(self):
        with self.assertRaises(ValueError):
            summarize([])

if __name__ == "__main__":
    unittest.main()
