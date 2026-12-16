import unittest
import json
import numpy as np
from g54 import replay

class MockRecognizer:
    def __init__(self,text,frame=0):
        self.n=0
        self.frame=frame
        self.text=text
    def AcceptWaveform(self,block):
        self.n+=1
        return self.n==self.frame
    def Result(self):
        return json.dumps(dict(text=self.text))
    FinalResult=Result

silent=bytes(640)
speech=np.random.default_rng(1867).integers(-6000,6000,320,dtype='<i2').tobytes()
clip=silent*5+speech*7+silent*16

class State(unittest.TestCase):
    def test_no_flush(self):
        self.assertFalse(replay(clip,MockRecognizer('stop'))['confirmed'])
        self.assertFalse(replay(clip[:-640],MockRecognizer('stop'),bounded=True)['confirmed'])
    def test_complete(self):
        r=replay(clip,MockRecognizer('stop'),bounded=True)
        self.assertTrue(r['confirmed'])
        self.assertEqual(r['pause'],7*320)
        self.assertEqual(r['decision'],28*320)
        self.assertTrue(replay(clip,MockRecognizer('stop',10))['confirmed'])
    def test_noncommands(self):
        for s in ['do not stop','stopwatch','the word is stop','stop and go','']:
            r=replay(clip,MockRecognizer(s,10))
            self.assertIsNotNone(r['pause'])
            self.assertFalse(r['confirmed'])
    def test_out_of_order(self):
        self.assertFalse(replay(clip,MockRecognizer('stop',1))['confirmed'])
        self.assertIsNone(replay(silent*20,MockRecognizer('stop',10))['pause'])

if __name__=='__main__':
    unittest.main()
