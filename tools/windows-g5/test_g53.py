from g53 import Interruption, replay, ROOT
import subprocess
import unittest
from concurrent.futures import Future

class FakeSpot:
    def create_stream(self):
        self.ready=False
        return self
    def accept_waveform(self,rate,x): self.ready=True
    def is_ready(self,s): return self.ready
    def decode_stream(self,s): self.ready=False
    def get_result(self,s): return 'STOP'

class Test(unittest.TestCase):
    def test_pause_is_latched(self):
        s=Interruption()
        s.start()
        s.candidate('STOP')
        self.assertEqual(s.state,'paused')
        s.submit()
        s.finish('Do not stop')
        s.finish('STOP')
        self.assertEqual(s.state,'paused')

    def test_exact_confirmation(self):
        for candidate,word in [('STOP','Stop now.'),('CANCEL','CANCEL task!')]:
            s=Interruption()
            s.start()
            s.candidate(candidate)
            s.submit()
            s.finish(word)
            self.assertEqual(s.state,'confirmed')

    def test_mismatch_and_context(self):
        for word in ('the word is stop','stopwatch','stop please','cancel','', 'stop and go'):
            s=Interruption()
            s.start()
            s.candidate('STOP')
            s.submit()
            s.finish(word)
            self.assertEqual(s.state,'paused')

    def test_stale(self):
        for seq in ('scusa','csua','suca','c'):
            s=Interruption()
            for k in seq:
                dict(s=s.start,c=lambda:s.candidate('STOP'),u=s.submit,a=lambda:s.finish('stop'))[k]()
            self.assertNotEqual(s.state,'confirmed')

    def test_independent_path(self):
        with subprocess.Popen(['node',str(ROOT/'g53.js')],stdin=subprocess.PIPE,stdout=subprocess.PIPE) as proc:
            r=replay(bytes(640*10),proc,None,FakeSpot())
            self.assertEqual(r['hit'],320)
            self.assertEqual(r['state'],'paused')
            self.assertEqual(r['texts'],[])

if __name__=='__main__':
    unittest.main()
