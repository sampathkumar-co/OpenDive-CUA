import unittest
from compare import correct, corroborate, replay, summary


def row(case, crop=False, pixel=(25,25)):
    return dict(case=case,crop=crop,layout="audio",query="Find target",expected="target",
                size=[100,100],box=[20,20,30,30],scale=1,
                crop_offset=[10,10] if crop else [0,0],
                proposal={"status":"target"},pixel=pixel,perception_ms=10)


class ComparisonTest(unittest.TestCase):
    def test_target_and_abstention_are_scored_separately(self):
        positive=row(0)
        absent={**row(1),"expected":"not_found","box":None}
        stopped={**absent,"proposal":{"status":"absent"},"pixel":None}
        self.assertTrue(correct(positive))
        self.assertFalse(correct(absent))
        self.assertTrue(correct(stopped))
        self.assertEqual(summary([positive,absent,stopped])["false_targets"],1)

    def test_independent_verifier_rejects_a_disagreeing_point(self):
        primary=[row(0),row(1)]
        verifier=[row(0),row(1,pixel=(55,55))]
        result=corroborate(primary,verifier)
        self.assertEqual(result["correct"],1)
        self.assertEqual(result["model_calls"],4)
        self.assertEqual(result["warm_p95_ms"],20)

    def test_agreement_and_fallback_count_every_call(self):
        local=[row(0),row(0,True,(15,15)),row(1),row(1,True,(55,55))]
        remote=[row(0),row(1)]
        result=replay(local,remote)
        self.assertEqual(result["remote_calls"],1)
        self.assertEqual(result["local_calls"],4)
        self.assertEqual(result["correct"],2)
        self.assertEqual(result["warm_p95_ms"],30)
        single=replay(local,remote,use_crop=False)
        self.assertEqual(single["local_calls"],2)
        self.assertEqual(single["remote_calls"],0)
        self.assertEqual(single["warm_p95_ms"],10)
        remote[1]["query"]="Different goal"
        with self.assertRaises(ValueError):
            replay(local,remote)


if __name__=="__main__":
    unittest.main()
