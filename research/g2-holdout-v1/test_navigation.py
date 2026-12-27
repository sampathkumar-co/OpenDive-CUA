import unittest
from unittest.mock import Mock,patch
from navigation import navigate,Refusal

class Navigation(unittest.TestCase):
    def setUp(self):
        self.root=dict(handle=1,pid=2)
        self.t=dict(root=self.root,process_created=4,runtime=[1],name="Group",role=50011,automation_id="x")
        self.c=dict(target=self.t,expanded=False,expand=True)
        self.g=dict(op="open",role=50011,name="Group")
        self.obs=dict(name="Group",automation_id="x",expanded="Collapsed")
        self.session=Mock()
        self.session.act.return_value={"verified":True,"dispatch_us":10}
        self.tree=Mock()
        self.tree.owns.return_value=True

    def run_case(self,approve,window=True,probe=None,goals=None):
        with patch("navigation.resolve",return_value=(self.root,self.c,[self.root])), patch("navigation.candidates",return_value=[self.root] if window else []):
            return navigate(self.tree,None,self.session,goals or [self.g],probe or Mock(return_value=self.obs),lambda a:approve)

    def test_denial(self):
        with self.assertRaises(Refusal):self.run_case(False)
        self.session.act.assert_not_called()

    def test_changed_scope(self):
        with self.assertRaises(Refusal):self.run_case(True,False)
        self.session.act.assert_not_called()

    def test_no_replay(self):
        with self.assertRaises(Refusal):self.run_case(True)
        self.session.act.assert_called_once()

    def test_repeated_target(self):
        probe=Mock(side_effect=[self.obs,dict(self.obs,expanded="Expanded")])
        with self.assertRaisesRegex(Refusal,"repeated"):self.run_case(True,probe=probe,goals=[self.g,self.g])
        self.session.act.assert_called_once()

    def test_disallow_content_changes(self):
        with self.assertRaises(Refusal):self.run_case(True,goals=[dict(self.g,op="edit")])
        self.session.act.assert_not_called()

if __name__=="__main__":unittest.main()
