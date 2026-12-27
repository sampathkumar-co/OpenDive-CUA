"""Five targeted scripted checks. No model calls."""
import queue
import unittest
from datetime import datetime,timezone
from unittest.mock import Mock,patch
import agent,desktop,helium

class Targeted(unittest.TestCase):
    def test_approval_matches_risky_buttons_and_allows_ten_harmless(self):
        for s in ("Confirm purchase","Buy now","Send message","Post reply","Publish now","Install package","Delete permanently","Turn off real-time protection","Place order","Pay now"):
            self.assertTrue(desktop.needs_approval(s,"button"),s)
        for s in ("Open","Settings","Search","Next","Back","Cancel","Close","Apply","Save","Refresh"):
            self.assertFalse(desktop.needs_approval(s,"button"),s)
        self.assertFalse(desktop.needs_approval("Order history","hyperlink"))

    def test_batch_numbers_preserve_identity(self):
        def c(rid,name):
            item=Mock();item.rid=(rid,);item.name=name;item.role="button";item.box=(0,0,10,10);return item
        a,b=c(1,"First"),c(2,"Second")
        target=agent.batch_target([a,b],1)
        self.assertEqual(agent.batch_index([b,a],target),0)
        self.assertIsNone(agent.batch_index([a],target))

    def test_helium_pacific_midnight_reset(self):
        before=datetime(2026,12,27,7,59,tzinfo=timezone.utc).timestamp()
        after=datetime(2026,12,27,8,0,tzinfo=timezone.utc).timestamp()
        self.assertEqual(helium.daily_count([{"time":before},{"time":after}],after),1)

    def test_reopen_settings_detects_address_and_skips_drawing(self):
        c=Mock();c.role="edit";c.name="Address";c.state.return_value="edge://settings/appearance"
        self.assertEqual(agent.settings_address([c]),"edge://settings/appearance")
        d=Mock();d.controls=[c];d.h=123
        with patch.object(agent,"settle",return_value=({},None)),patch.object(agent,"guard"),patch.object(agent,"keys"),patch.object(agent,"wait"),patch.object(agent,"type_literal") as write:
            self.assertEqual(agent.reopen_settings(d),"settings page reopened")
            self.assertEqual([call.args[1] for call in write.call_args_list],["about:blank","edge://settings/appearance"])
        c.state.return_value="https://example.com/drawing"
        self.assertIsNone(agent.settings_address([c]))

    def test_helium_timeout_and_stop(self):
        class DummyThread:
            calls=0
            def __init__(self,**kwargs):pass
            def start(self):DummyThread.calls+=1
        clock=iter(range(0,200,10))
        with patch.object(agent,"reopen_settings",return_value="settings page reopened"),patch.object(agent,"settle",return_value=({"controls":[],"values":[]},"")),patch.object(agent.threading,"Thread",DummyThread),patch.object(agent.time,"monotonic",side_effect=lambda:next(clock)),patch.object(agent.queue.Queue,"get",side_effect=queue.Empty),patch.object(agent,"guard"):
            result=agent.think(None,"goal","judge")
        self.assertTrue(result["timed_out"]);self.assertEqual(DummyThread.calls,2)
        with patch.object(agent,"reopen_settings"),patch.object(agent,"settle",return_value=({"controls":[],"values":[]},"")),patch.object(agent.threading,"Thread",DummyThread),patch.object(agent,"guard",side_effect=agent.Stop("stopped")):
            with self.assertRaises(agent.Stop):agent.think(None,"goal","judge")

if __name__=="__main__":unittest.main()
