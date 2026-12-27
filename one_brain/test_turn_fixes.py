import unittest
from unittest.mock import Mock,patch
import agent
from desktop import Desktop

class Changes(unittest.TestCase):
    def test_drain_discards_old_turn_before_next_picture(self):
        client=Mock()
        turn={"words":"","heard":""}
        with patch.object(agent,"listen",side_effect=[
            [{"id":"old","name":"click_name"}],[]]) as listen:
            agent.drain_turn(client,turn,None,None,None,None)
        self.assertEqual(listen.call_count,2)
        self.assertEqual(client.send.call_args.args[0]["toolResponse"]["functionResponses"][0]["id"],"old")

    def test_spoken_completion_vs_future_action(self):
        self.assertTrue(agent.finished_words("I have finished the task."))
        self.assertFalse(agent.finished_words("I will finish the task now."))
        self.assertFalse(agent.finished_words("It is not done."))

    def test_stale_requires_one_matching_name_type_and_place(self):
        old=Mock(name="old")
        old.name="Save";old.role="button";old.box=(1,2,3,4)
        replacement=Mock()
        replacement.name="Save";replacement.role="button";replacement.box=old.box
        desk=Desktop();desk.details={}
        with patch("desktop.inspect",return_value=[replacement]):
            self.assertIs(desk.retry_stale(1,old),replacement)
        with patch("desktop.inspect",return_value=[replacement,replacement]):
            with self.assertRaises(ValueError):desk.retry_stale(1,old)

if __name__=="__main__":unittest.main()
