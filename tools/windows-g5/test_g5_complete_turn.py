import unittest
import numpy as np
from g5_complete_turn import Review,proposal,normalize,validate_pcm,MAX_SECONDS
from g5_session import SR
class Tests(unittest.TestCase):
 def test_no_emit_before_review(self):
    events=[];r=Review(events.append)
    self.assertEqual(r.stage("List files."),"TEXT list files")
    self.assertEqual(events,[]);r.discard();self.assertFalse(r.confirm())
    r.stage("List files.");self.assertTrue(r.confirm());self.assertFalse(r.confirm())
    self.assertEqual(events,["TEXT list files"])
 def test_stop_full_turn_only(self):
    for text in ("do not stop now","the phrase is cancel task","stop reading","stopwatch"):
        self.assertNotEqual(proposal(text,False),"STOP")
        self.assertIsNone(proposal(text,True))
    events=[];r=Review(events.append);r.stage("Stop now.")
    self.assertEqual(events,[]);r.confirm();r.stop();self.assertEqual(events,["STOP"])
 def test_one_command_and_immediate_manual_stop(self):
    events=[];r=Review(events.append);r.stage("show files");r.confirm()
    self.assertIsNone(r.stage("read notes"));r.stage("stop now");r.stop()
    self.assertFalse(r.confirm());self.assertIsNone(r.stage("list"));self.assertEqual(events,["TEXT show files","STOP"])
 def test_invalid_and_silence(self):
    for t in ("","a\nb","a\x00b","x"*121):self.assertIsNone(proposal(t,False))
    for x in (np.zeros(0),np.ones(3)*2,np.array([np.nan]),np.zeros(MAX_SECONDS*SR+1)):
        with self.assertRaises(ValueError):validate_pcm(x)
if __name__=="__main__":unittest.main()
