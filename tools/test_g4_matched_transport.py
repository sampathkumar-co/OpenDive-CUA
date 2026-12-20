import hashlib
import io
import tempfile
import unittest
from pathlib import Path

from PIL import Image

from g4_matched_transport import frame, jpeg, point, result


class TransportTest(unittest.TestCase):
    def test_native_jpeg_keeps_pixel_geometry(self):
        image=Image.new("RGB",(4096,720),"#123456")
        blob,quality=jpeg(image)
        self.assertLessEqual(len(blob),300_000)
        self.assertGreaterEqual(quality,20)
        with Image.open(io.BytesIO(blob)) as decoded:
            self.assertEqual(decoded.size,image.size)

    def test_normalized_and_pixel_points_map_to_same_native_target(self):
        reduced=Image.new("RGB",(800,400))
        blob,_=jpeg(reduced)
        case={"id":"fixture","ui_type":"icon","img_size":[3200,1600],"sha256":"owned","bbox":[790,390,810,410]}
        for units,proposal in (("normalized",{"status":"target","x":250,"y":250}),
                               ("pixel",{"status":"target","x":200,"y":100})):
            row=result(case,"resized",units,reduced,blob,90,proposal,0)
            self.assertEqual(row["native_point"],[800,400])
            self.assertTrue(row["correct"])

    def test_out_of_bounds_and_ambiguous_points_have_no_target(self):
        for answer in ({"status":"target","x":400,"y":80},
                       {"status":"target","x":True,"y":5},
                       {"status":"ambiguous","x":10,"y":10}):
            self.assertIsNone(point(answer,(400,200),"pixel"))

    def test_source_digest_is_verified_before_encoding(self):
        with tempfile.TemporaryDirectory() as folder:
            root=Path(folder)
            path=root/"owned.png"
            Image.new("RGB",(80,32)).save(path)
            case={"image_file":path.name,"img_size":[80,32],"sha256":hashlib.sha256(path.read_bytes()).hexdigest()}
            self.assertEqual(frame(root,case,"native").size,(80,32))
            case["sha256"]="0"*64
            with self.assertRaisesRegex(ValueError,"hash mismatch"):
                frame(root,case,"native")


if __name__=="__main__":
    unittest.main()
