import unittest
from g57_timing import HopTiming

class Clock:
    now = 0
    def __call__(self): return self.now
    def advance(self, ms): self.now += int(ms*1e6)

def measure(values):
    clock=Clock(); timing=HopTiming(clock=clock)
    for value in values:
        timing.begin(); clock.advance(value); timing.end()
    return timing.summary()

class TimingTests(unittest.TestCase):
    def test_no_debt(self):
        x=measure([1,2,3,8]); self.assertEqual(x['deadline_misses'],0)
        self.assertEqual(x['p95_ms'],8); self.assertEqual(x['rtf'],14/32)
    def test_backlog(self):
        x=measure([18,2,2,1]); self.assertEqual(x['processing_over_budget'],1)
        self.assertEqual(x['deadline_misses'],2); self.assertEqual(x['max_queue_debt_ms'],10)
    def test_average_hides_stall(self):
        x=measure([1]*99+[24]); self.assertLess(x['rtf'],1)
        self.assertEqual(x['p95_ms'],1); self.assertEqual(x['max_ms'],24)
        self.assertEqual(x['deadline_misses'],1)
    def test_exact_deadline(self):
        self.assertEqual(measure([8]*10)['deadline_misses'],0)
    def test_lifecycle(self):
        t=HopTiming()
        with self.assertRaises(RuntimeError): t.summary()
        with self.assertRaises(RuntimeError): t.end()
        t.begin()
        with self.assertRaises(RuntimeError): t.begin()
        with self.assertRaises(RuntimeError): t.summary()
        t.end(); self.assertEqual(t.summary()['hops'],1)
    def test_clock_reversal(self):
        c=Clock(); t=HopTiming(clock=c); t.begin(); c.now=-1
        with self.assertRaises(RuntimeError): t.end()
    def test_invalid_config(self):
        with self.assertRaises(ValueError): HopTiming(hop=0)
        with self.assertRaises(ValueError): HopTiming(sample_rate=0)

class IntegrationTests(unittest.TestCase):
    def test_adapter_instrumentation_preserves_output(self):
        import numpy as np
        from g57_dtln import DTLN
        class Fake:
            def __init__(self, first): self.first=first; self.data={}
            def set_tensor(self,index,value): self.data[index]=value.copy()
            def invoke(self): pass
            def get_tensor(self,index):
                if index==4: return self.data[1]+1
                return np.ones_like(self.data[0]) if self.first else self.data[0]*.25
        model=DTLN.__new__(DTLN)
        model.models=[Fake(True),Fake(False)]
        model.inputs=[[dict(index=i,shape=(1,2)) for i in range(3)] for _ in range(2)]
        model.outputs=[[dict(index=3),dict(index=4)] for _ in range(2)]
        rng=np.random.default_rng(17)
        render=rng.normal(0,.05,4096).astype(np.float32)
        mic=rng.normal(0,.05,4096).astype(np.float32)
        timing=HopTiming()
        np.testing.assert_array_equal(model.apply(render,mic),model.apply(render,mic,timing=timing))
        self.assertEqual(timing.summary()['hops'],32)

if __name__=='__main__': unittest.main(verbosity=2)
