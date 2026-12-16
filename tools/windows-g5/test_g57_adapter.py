"""Device-free adapter contract tests; test doubles, NOT neural inference."""
import sys
import types
import unittest
from unittest.mock import patch
import numpy as np
from g57_dtln import DTLN

class FakeInterpreter:
    def __init__(self, model_path, num_threads):
        self.first=model_path.endswith('_1.tflite')
        self.width=257 if self.first else 512
        self.data={}
        self.states_seen=[]
        assert num_threads==1
    def allocate_tensors(self): pass
    def detail(self, index, state=False):
        return dict(index=index,shape=(1,2) if state else (1,1,self.width),dtype=np.float32)
    def get_input_details(self): return [self.detail(0),self.detail(1,True),self.detail(2)]
    def get_output_details(self): return [self.detail(3),self.detail(4,True)]
    def set_tensor(self,index,value):
        detail=self.get_input_details()[index]
        assert value.shape==detail['shape'] and value.dtype==detail['dtype']
        self.data[index]=value.copy()
    def invoke(self):
        self.states_seen.append(self.data[1].copy())
        self.data[3]=np.ones_like(self.data[0]) if self.first else self.data[0]*np.float32(.25)
        self.data[4]=self.data[1]+np.float32(1)
    def get_tensor(self,index): return self.data[index].copy()

class Adapter(unittest.TestCase):
    def setUp(self):
        package=types.ModuleType('ai_edge_litert')
        module=types.ModuleType('ai_edge_litert.interpreter')
        module.Interpreter=FakeInterpreter
        with patch.dict(sys.modules,{'ai_edge_litert':package,'ai_edge_litert.interpreter':module}):
            self.adapter=DTLN('fixture')
        self.zero=np.zeros(4096,np.float32)
    def test_emission_delay(self):
        mic=self.zero.copy();mic[800]=.25
        y=self.adapter.apply(self.zero,mic)
        self.assertEqual(int(np.argmax(np.abs(y))),800+384)
        self.assertAlmostEqual(float(y[1184]),.25,places=6)
    def test_prefix(self):
        mic=np.random.default_rng(24).normal(0,.04,4096).astype(np.float32)
        np.testing.assert_allclose(self.adapter.apply(self.zero,mic)[:2048],self.adapter.apply(self.zero[:2048],mic[:2048]),atol=1e-6)
    def test_state_progression_and_reset(self):
        self.adapter.apply(self.zero,self.zero)
        self.adapter.apply(self.zero[:128],self.zero[:128])
        for m in self.adapter.models:
            self.assertEqual(len(m.states_seen),33)
            np.testing.assert_array_equal(m.states_seen[31],np.full((1,2),31,np.float32))
            np.testing.assert_array_equal(m.states_seen[32],np.zeros((1,2),np.float32))
    def test_invalid_input(self):
        for a,b in [(self.zero[:-1],self.zero),(self.zero[:0],self.zero[:0]),(self.zero+np.nan,self.zero)]:
            with self.assertRaises(ValueError): self.adapter.apply(a,b)
    def test_silence(self):
        np.testing.assert_array_equal(self.adapter.apply(self.zero,self.zero),self.zero)

if __name__=='__main__': unittest.main(verbosity=2)
