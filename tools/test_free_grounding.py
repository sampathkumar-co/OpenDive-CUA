"""Regressions for review-only evaluation scoring."""
import unittest

from benchmark_decision_grounding import score_selection
from benchmark_free_grounding import projected
from summarize_g4_free_evaluation import interval


class GroundingScoreTest(unittest.TestCase):
    def test_projection_uses_each_named_axis(self):
        args={"status":"target","left":100,"top":200,"right":350,"bottom":900}
        self.assertEqual(projected(args,(1000,500)),{"status":"target","box":[100,100,350,450]})

    def test_unknown_or_contradictory_geometry_is_rejected(self):
        for value in ({"status":"target","left":100,"top":0,"right":50,"bottom":1000},
                      {"status":"target","left":True,"top":0,"right":200,"bottom":300},
                      {"status":"ambiguous","left":0,"top":-1,"right":-1,"bottom":-1}):
            with self.subTest(value=value), self.assertRaises(ValueError):
                projected(value,(100,200))

    def test_decision_presence_does_not_count_as_localization(self):
        response={"answers":{"present":{"noul":.99},"ambiguous":{"noul":.01},
                             "next_action":{"choice":"abstain"}}}
        result=score_selection(response,[],[20,20,45,45],"target")
        self.assertTrue(result["present_correct"])
        self.assertFalse(result["exact"])

    def test_decision_expected_absence_with_a_selected_target_is_a_false_proposal(self):
        response={"answers":{"present":{"noul":.05},"ambiguous":{"noul":.01},
                             "next_action":{"choice":"c1"}}}
        candidate={"id":"c1","region":{"x":20,"y":20,"width":25,"height":25}}
        result=score_selection(response,[candidate],None,"not_found")
        self.assertTrue(result["false_target"])
        self.assertFalse(result["exact"])

    def test_small_sample_interval_preserves_uncertainty(self):
        self.assertEqual(interval(0,0),None)
        lo,hi=interval(1,32)
        self.assertLess(lo,.03125)
        self.assertGreater(hi,.03125)


if __name__=="__main__":
    unittest.main()
