import pathlib,tempfile,unittest
from PIL import Image
from g4_prepare_kaggle import convert
from g4_benchmark import score
class Tests(unittest.TestCase):
 def test_resize_and_preserve_box(self):
  with tempfile.TemporaryDirectory() as td:
   c=convert({"bbox":[100,200,300,400],"split":"desktop","type":"icon","instruction":"Locate target","id":"desktop:0"},Image.new("RGB",(3840,2160)),pathlib.Path(td),0)
   self.assertEqual((c["width"],c["height"]),(1920,1080))
   self.assertEqual(c["target_box"],[50,100,200,300])
   self.assertFalse(c["critical"])
 def test_invalid_source_box(self):
  with tempfile.TemporaryDirectory() as td:
   with self.assertRaises(ValueError):convert({"bbox":[95,95,10,10]},Image.new("RGB",(100,100)),pathlib.Path(td),0)
if __name__=="__main__":unittest.main()
