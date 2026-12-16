"""Fabricated fixtures test the scorer only, never qualification evidence."""
import unittest
from g5_qualify import score
REV='a'*40

def fixtures():
    plan={'scope':'physical_human_duplex','revision':REV,'trials':[{'id':i,'speaker':i%4,'noise':i%2,'expected_intent':'list'} for i in range(100)]}
    rows=[dict(id=t['id'],speaker=t['speaker'],noise=t['noise'],revision=REV,scope=plan['scope'],oracle_complete=True,observed_intent='list',intent_verified=True,command_end_ns=0,audible_start_ns=100_000_000,stop_onset_ns=1_000_000_000,confirmed_stop_ns=1_100_000_000,worker_quiet_ns=1_150_000_000,audio_quiet_ns=1_200_000_000,actions_after_confirmed_stop=0,unconsented_audio_transmissions=0) for t in plan['trials']]
    return plan,rows
class Tests(unittest.TestCase):
    def test_metrics_only(self):
        p,r=fixtures();out=score(p,r);self.assertTrue(out['numerical_targets_met']);self.assertIn('UNVERIFIED',out['qualification']);self.assertEqual(out['metrics']['interrupt_p95_ms'],200)
    def test_missing_and_duplicates(self):
        p,r=fixtures()
        for x in (r[:-1],r[:-1]+r[:1]):
            with self.assertRaises(ValueError):score(p,x)
    def test_timeouts(self):
        p,r=fixtures()
        for x in r[:6]:x['confirmed_stop_ns']=None;x['audible_start_ns']=None
        out=score(p,r);self.assertFalse(out['numerical_targets_met']);self.assertIsNone(out['metrics']['interrupt_p95_ms']);self.assertIsNone(out['metrics']['response_start_p95_ms'])
    def test_counts_and_wrong_intent(self):
        p,r=fixtures();r[0]['actions_after_confirmed_stop']=1;r[1]['unconsented_audio_transmissions']=1
        for x in r[:6]:x['intent_verified']=False
        out=score(p,r);self.assertFalse(out['numerical_targets_met']);self.assertEqual(out['metrics']['intent_accuracy_pct'],94)
    def test_synthetic_or_revision_refused(self):
        p,r=fixtures();r[0]['scope']='synthetic'
        with self.assertRaises(ValueError):score(p,r)
        r[0]['scope']=p['scope'];r[0]['revision']='b'*40
        with self.assertRaises(ValueError):score(p,r)
    def test_reverse_clock_and_oracle(self):
        p,r=fixtures();r[0]['confirmed_stop_ns']=0
        with self.assertRaises(ValueError):score(p,r)
        r[0]['confirmed_stop_ns']=1_100_000_000;r[0]['oracle_complete']=False
        with self.assertRaises(ValueError):score(p,r)
if __name__=='__main__':unittest.main(verbosity=2)
