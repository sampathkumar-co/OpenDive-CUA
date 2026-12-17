"""Regression tests for window and target resolution. No desktop input."""
import unittest
from unittest.mock import Mock,patch
import owned

class DiscoveryTests(unittest.TestCase):
    def setUp(self):
        self.a={"handle":10,"pid":111,"name":"same","class":"generic"}
        self.b=dict(self.a,handle=20,pid=222)
        self.goal={"role":50019,"name":"Destination"}
        self.tree=Mock(pid=111)
        self.tree.pids.return_value={111,222}
        self.session=Mock()
        self.row={}

    def resolve(self,roots,responses):
        def act(req):
            self.assertIn(req["type"],("desktop_uia_observe_named","desktop_uia_observe_role"))
            if req["type"]=="desktop_uia_observe_named":self.assertEqual(req.get("name"),self.goal.get("name"))
            root=req["window"]
            return {"controls":[{"target":{"name":name,"role":50019,"root":root}}
                                for name in next(responses)]}
        self.session.act.side_effect=act
        with patch.object(owned,"candidates",return_value=roots),patch.object(owned.time,"sleep"):
            return owned.resolve(self.tree,None,self.session,self.goal,self.row)

    def test_same_title_helper_and_descendant(self):
        root,_,_=self.resolve([self.a,self.b],iter([[],["Destination"]]))
        self.assertEqual(root,self.b)
        self.assertTrue(self.row["owned_descendant"])

    def test_reverse_order(self):
        root,_,_=self.resolve([self.b,self.a],iter([["Destination"],[]]))
        self.assertEqual(root,self.b)

    def test_multiple_owned_matches(self):
        with self.assertRaisesRegex(RuntimeError,"ambiguous"):
            self.resolve([self.a,self.b],iter([["Destination"],["Destination"]]))

    def test_unnamed_multiple_edits(self):
        self.goal.pop("name")
        with self.assertRaisesRegex(RuntimeError,"ambiguous"):
            self.resolve([self.a],iter([["First","Second"]]))

    def test_late_elements(self):
        self.resolve([self.a],iter([[],[],["Destination"]]))
        self.assertEqual(self.row["observations"],3)

    def test_no_live_process(self):
        self.tree.pids.return_value=set()
        with self.assertRaisesRegex(RuntimeError,"no live"):
            self.resolve([self.a],iter([]))
        self.session.act.assert_not_called()

    def test_no_unbounded_search(self):
        with self.assertRaisesRegex(RuntimeError,"unique"):
            self.resolve([self.a],iter([[]]*16))
        self.assertEqual(self.session.act.call_count,16)

    def test_provider_failure_does_not_pick_another_window(self):
        self.session.act.side_effect=RuntimeError("provider refused")
        with patch.object(owned,"candidates",return_value=[self.a,self.b]),patch.object(owned.time,"sleep"):
            with self.assertRaisesRegex(RuntimeError,"provider refused"):
                owned.resolve(self.tree,None,self.session,self.goal,self.row)
        self.assertEqual(self.session.act.call_count,1)

if __name__=="__main__":unittest.main()
