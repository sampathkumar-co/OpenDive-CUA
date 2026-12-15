import copy
import hashlib
import json
import tempfile
import unittest
from pathlib import Path
from tools.gatecheck import evaluate

REV = 'a' * 40
CONTRACT = {'version': 1, 'gates': [
    {'id':'G0','depends':[],'evidence':['log'],'requirements':[{'metric':'tests','op':'ge','value':10},{'metric':'safe','op':'eq','value':True}]},
    {'id':'G1','depends':['G0'],'evidence':[],'requirements':[{'metric':'latency','op':'le','value':5}]}
]}

class GateTests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root = Path(self.tmp.name)
        (self.root/'log').write_bytes(b'test log')
        self.e = {'version':1,'revision':REV,'contract_sha256':hashlib.sha256(json.dumps(CONTRACT,sort_keys=True,separators=(',',':')).encode()).hexdigest(),'gates':{
            'G0':{'metrics':{'tests':10,'safe':True},'artifacts':[{'path':'log','kind':'log','sha256':hashlib.sha256(b'test log').hexdigest()}]},
            'G1':{'metrics':{'latency':5}}}}
    def run_gate(self): return evaluate(CONTRACT,self.e,self.root,REV)
    def test_boundary_pass(self): self.assertTrue(all(x['status']=='CRITERIA_MET' for x in self.run_gate().values()))
    def test_dependency(self):
        self.e['gates']['G0']['metrics']['tests']=9
        self.assertEqual(self.run_gate()['G1']['status'],'BLOCKED')
    def test_missing(self):
        del self.e['gates']['G0']['metrics']['safe']
        self.assertEqual(self.run_gate()['G0']['status'],'BLOCKED')
    def test_wrong_type(self):
        self.e['gates']['G0']['metrics']['safe']=1
        self.assertEqual(self.run_gate()['G0']['status'],'FAIL')
    def test_nan(self):
        self.e['gates']['G1']['metrics']['latency']=float('nan')
        self.assertEqual(self.run_gate()['G1']['status'],'FAIL')
    def test_tampered_artifact(self):
        (self.root/'log').write_bytes(b'other')
        self.assertEqual(self.run_gate()['G0']['status'],'FAIL')
    def test_missing_artifact(self):
        self.e['gates']['G0']['artifacts']=[]
        self.assertEqual(self.run_gate()['G0']['status'],'BLOCKED')
    def test_escape(self):
        self.e['gates']['G0']['artifacts'][0]['path']='../log'
        self.assertEqual(self.run_gate()['G0']['status'],'FAIL')
    def test_revision(self):
        self.e['revision']='b'*40
        with self.assertRaises(ValueError): self.run_gate()
    def test_contract(self):
        self.e['contract_sha256']='wrong'
        with self.assertRaises(ValueError): self.run_gate()
    def test_latency(self):
        self.e['gates']['G1']['metrics']['latency']=5.01
        self.assertEqual(self.run_gate()['G1']['status'],'FAIL')
    def test_boolean_numeric(self):
        self.e['gates']['G1']['metrics']['latency']=True
        self.assertEqual(self.run_gate()['G1']['status'],'FAIL')

if __name__=='__main__': unittest.main()
