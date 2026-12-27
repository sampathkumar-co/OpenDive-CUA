import unittest
from capabilities import plan,typed_read,suggest,Refusal

class Actions(unittest.TestCase):
    def setUp(self):
        self.t=dict(root={"pid":17},runtime=[42],process_created=50,role=50011,name="Browse",automation_id="id")
        self.c=dict(target=self.t,select=False,expand=True,expanded=False,invoke=True,label="Browse",content="Browse")
        self.g=dict(op="open",name="Browse",role=50011)
        self.b=dict(name="Browse",automation_id="id",value=None,expanded="Collapsed",selected=None)

    def test_expand_before_invoke(self):
        action,check=plan(self.c,self.g,self.b)
        self.assertEqual(action["type"],"desktop_uia_expand")
        self.assertFalse(check(self.b))
        self.assertTrue(check(dict(self.b,expanded="Expanded")))

    def test_frozen_select_never_opens(self):
        with self.assertRaises(Refusal):plan(self.c,dict(self.g,op="select"),self.b)

    def test_no_blind_invoke(self):
        with self.assertRaises(Refusal):plan(dict(self.c,expand=False),self.g,self.b)

    def test_witness(self):
        w=dict(self.t,runtime=[43],role=50020,automation_id="status",name="Status")
        action,check=plan(dict(self.c,expand=False),dict(self.g,witness=w,before="idle",after="done"),self.b)
        self.assertEqual(action["type"],"desktop_uia_invoke")
        self.assertTrue(check(dict(w,value="done")))
        self.assertFalse(check(dict(w,value="idle")))

    def test_reject_stale(self):
        with self.assertRaises(Refusal):plan(self.c,self.g,dict(self.b,automation_id="new"))

    def test_selection_requires_change(self):
        c=dict(self.c,expand=False,select=True,selected=False)
        b=dict(self.b,selected=False)
        self.assertEqual(plan(c,self.g,b)[0]["type"],"desktop_uia_select")
        with self.assertRaises(Refusal):plan(c,self.g,dict(b,selected=True))

    def test_separate_state_from_label(self):
        self.assertTrue(typed_read(self.c,self.b))
        self.assertFalse(typed_read(self.c,dict(self.b,selected=True)))
        self.assertFalse(typed_read(dict(self.c,content=None),self.b))

    def test_review_does_not_dispatch(self):
        g=dict(self.g,name="&Browse...")
        proposal=suggest([self.c],g)
        self.assertNotIn("target",proposal)
        self.assertIsNone(suggest([self.c,self.c],g))
        with self.assertRaises(Refusal):plan(self.c,g,self.b)

if __name__=="__main__":unittest.main()
