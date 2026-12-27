"""Scripted checks of evidence handling. No provider calls."""
import json
import unittest
from unittest.mock import patch
import agent

class EvidenceTests(unittest.TestCase):
    def test_changed_and_unknown(self):
        self.assertEqual(agent.outcome({"value":"old"},{"value":"new"}),"changed")
        self.assertEqual(agent.outcome({"value":"old"},{"value":"old"}),"unknown")
        self.assertEqual(agent.outcome(None,{"value":"new"}),"unknown")

    def test_unverified_action_does_not_repeat(self):
        self.assertTrue(agent.repeat_unverified({"outcome":"unknown","after":{"id":1}},{"id":1}))
        self.assertFalse(agent.repeat_unverified({"outcome":"unknown","after":{"id":1}},{"id":2}))
        self.assertFalse(agent.repeat_unverified({"outcome":"changed","after":{"id":1}},{"id":1}))

    def test_bare_success_is_not_evidence(self):
        self.assertFalse(agent.supported_done("DONE"))
        self.assertFalse(agent.supported_done("DONE: the task is completed."))
        self.assertTrue(agent.supported_done("DONE: The field shows pear."))

    def test_final_judge_receives_evidence_not_fast_claim(self):
        sent=[]
        class Fake:
            def connect(self):pass
            def close(self):pass
            def image(self,*args):pass
            def send(self,value):sent.append(value)
            def read(self,timeout):
                return {"serverContent":{"outputTranscription":{"text":"NOT DONE. The terminal condition is not visible."}}}
        state={"controls":[[1,"button","Ctrl+J",0,0,20,20]],"values":[]}
        with patch.object(agent,"settle",return_value=(state,"png")),patch.object(agent.helium,"judge",return_value={"text":"NOT DONE: condition missing."}) as judge:
            result=agent.think(None,"Bind Ctrl+J when terminal has focus","judge","FAST says completed")
        self.assertNotIn("FAST says completed",str(judge.call_args))
        self.assertEqual(judge.call_args.args[2],state)
        self.assertTrue(result["text"].startswith("NOT DONE"))

if __name__=="__main__":unittest.main()
