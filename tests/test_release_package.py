import hashlib
import importlib.util
import json
from pathlib import Path
import struct
import tempfile
import unittest
import zipfile

ROOT = Path(__file__).resolve().parents[1]
spec = importlib.util.spec_from_file_location("package_windows", ROOT / "tools/package_windows.py")
module = importlib.util.module_from_spec(spec)
spec.loader.exec_module(module)

class PackageTest(unittest.TestCase):
    def test_reproducible_manifest_and_no_overwrite(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            exe = root / "fixture.exe"
            # Synthetic PE header only, never executed.
            b = bytearray(128)
            b[:2] = b"MZ"
            struct.pack_into("<I", b, 60, 64)
            b[64:68] = b"PE\x00\x00"
            struct.pack_into("<H", b, 68, 0x8664)
            struct.pack_into("<H", b, 88, 0x20b)
            exe.write_bytes(b)
            a, c = root / "a.zip", root / "b.zip"
            module.package(exe, a, "a"*40)
            module.package(exe, c, "a"*40)
            self.assertEqual(a.read_bytes(), c.read_bytes())
            self.assertEqual(module.verify_package(a, "a"*40)["architecture"], "x64")
            with self.assertRaises(ValueError):
                module.verify_package(a, "b"*40)
            corrupt = root / "corrupt.zip"
            with zipfile.ZipFile(a) as good, zipfile.ZipFile(corrupt, "w") as bad:
                for name in good.namelist():
                    data = good.read(name)
                    bad.writestr(name, data+b"changed" if name=="README.md" else data)
            with self.assertRaises(ValueError):
                module.verify_package(corrupt, "a"*40)
            with zipfile.ZipFile(a) as z:
                m = json.loads(z.read("manifest.json"))
                self.assertFalse(m["signed"])
                self.assertFalse(m["qualification"])
                self.assertEqual(set(z.namelist()), set(m["files"]) | {"manifest.json"})
                for name, row in m["files"].items():
                    data = z.read(name)
                    self.assertEqual(len(data), row["size"])
                    self.assertEqual(hashlib.sha256(data).hexdigest(), row["sha256"])
            with self.assertRaises(FileExistsError):
                module.package(exe, a, "a"*40)
            with self.assertRaises(ValueError):
                module.package(exe, root / "bad.zip", "main")
            exe.write_bytes(b"not executable")
            with self.assertRaises(ValueError):
                module.package(exe, root / "bad.zip", "a"*40)
