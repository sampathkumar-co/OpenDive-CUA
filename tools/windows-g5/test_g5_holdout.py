import unittest
import g5_holdout as h


class Protocol(unittest.TestCase):
    def test_coverage_and_separation(self):
        files = [f"mini_speech_commands/{word}/{i:08x}_nohash_1.wav"
                 for i in range(1200) for word in ("stop", *h.WORDS)]
        cases = h.select(files)
        self.assertEqual(cases, h.select(reversed(files)))
        ids = [h.speaker(row[k]) for row in cases for k in ("stop", "other")]
        render = {h.speaker(row["render"]) for row in cases}
        self.assertEqual(len(set(ids)), 240)
        self.assertFalse(render.intersection(ids))
        self.assertEqual(len(render), 8)
        with self.assertRaises(ValueError):
            h.select(files[:100])

    def test_time_boundaries(self):
        for t, status in [(None,"miss"), (99,"early"), (100,"timely"),
                          (4100,"timely"), (4101,"late")]:
            self.assertEqual(h.classify(100, t, False), status)
        self.assertEqual(h.classify(None, 1, False), "unscorable")
        self.assertEqual(h.classify(None, 1, True), "false_pause")
        self.assertEqual(h.classify(None, None, True), "correct_rejection")

    def test_no_survivorship_bias(self):
        rows = [dict(index=i, room="simple" if i%2 else "dense", quiet=i%2==0,
                     kind=k, sensitive=b, onset=100, hit=200, input_sha256="same",
                     status="miss" if i<7 else "timely")
                for i in range(h.COUNT) for b in (False,True) for k in ("stop","other","negative")]
        self.assertIsNone(h.summarize(rows)[0]["p95_ms"])
        for bad in [rows[:-1],rows+[rows[0]], [dict(rows[0],input_sha256="different")]+rows[1:]]:
            with self.assertRaises(ValueError):
                h.summarize(bad)


if __name__ == "__main__":
    unittest.main()
