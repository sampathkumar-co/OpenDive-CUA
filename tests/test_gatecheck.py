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


class DevelopmentContractTests(unittest.TestCase):
    def test_only_g1_independent_review_removed(self):
        root=Path(__file__).resolve().parents[1]/"gates"
        original=json.loads((root/"contract-v1.json").read_text(encoding="utf-8"))
        active=json.loads((root/"contract-development-v1.json").read_text(encoding="utf-8"))
        expected=copy.deepcopy(original)
        expected["description"]=active["description"]
        g1=next(g for g in expected["gates"] if g["id"]=="G1")
        g1["requirements"]=[r for r in g1["requirements"] if r["metric"]!="independent_review_pass"]
        self.assertEqual(active,expected)
        self.assertNotEqual(original,active)


class G0ManifestTests(unittest.TestCase):
    """Synthetic evidence-parser tests only; never used as runtime evidence."""
    def setUp(self):
        from tools.qualify_g0 import inspect
        self.inspect = inspect
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        commands = {
            "rustc": ["rustc", "-Vv"],
            "cargo": ["cargo", "-V"],
            "release": ["cargo", "build", "--release", "--all-features", "--locked", "--offline"],
            "all_features": ["cargo", "test", "--all-targets", "--all-features", "--locked", "--offline", "--", "--nocapture"],
            "no_model": ["cargo", "test", "--all-targets", "--no-default-features", "--locked", "--offline", "--", "--nocapture"],
            "gatechecker": ["python", "-m", "unittest", "discover", "-s", "tests", "-p", "test_gatecheck.py", "-v"],
        }
        self.m = dict(revision=REV, tracked_worktree_dirty=False, os="Linux-test",
                      contract_sha256="contract", cargo_lock_tracked=True,
                      cargo_lock_sha256="lock", cargo_lock_committed_sha256="lock",
                      cargo_lock_final_sha256="lock", tracked_worktree_dirty_final=False, commands=[])
        for label, argv in commands.items():
            log = self.root / (label + ".txt")
            log.write_text("Ran 12 tests\nOK\n" if label=="gatechecker" else "test fixture ... ok\n", encoding="utf-8")
            self.m["commands"].append(dict(label=label, argv=argv, exit_code=0,
                path=log.name, sha256=hashlib.sha256(log.read_bytes()).hexdigest()))
    def inspect_manifest(self):
        (self.root/"manifest.json").write_text(json.dumps(self.m), encoding="utf-8")
        return self.inspect(self.root, REV, "linux", "contract", "lock")
    def test_valid_manifest_shape(self):
        self.assertEqual(self.inspect_manifest()[:2], (1, 12))
    def test_filtered_or_incomplete_cargo_command_rejected(self):
        self.m["commands"][3]["argv"].remove("--all-targets")
        with self.assertRaises(AssertionError):
            self.inspect_manifest()
    def test_reused_log_rejected(self):
        c, d = self.m["commands"][3:5]
        d["path"], d["sha256"] = c["path"], c["sha256"]
        with self.assertRaises(AssertionError):
            self.inspect_manifest()
    def test_reused_log_alias_rejected(self):
        c, d = self.m["commands"][3:5]
        d["path"], d["sha256"] = "./" + c["path"], c["sha256"]
        with self.assertRaises(AssertionError):
            self.inspect_manifest()
    def test_hardlinked_log_alias_rejected(self):
        c, d = self.m["commands"][3:5]
        alias = self.root / d["path"]
        alias.unlink()
        alias.hardlink_to(self.root / c["path"])
        d["sha256"] = c["sha256"]
        with self.assertRaises(AssertionError):
            self.inspect_manifest()
    def test_manifest_type_confusion_rejected(self):
        for field, bad in [("tracked_worktree_dirty", 0), ("cargo_lock_tracked", 1)]:
            original = self.m[field]
            self.m[field] = bad
            with self.assertRaises(AssertionError):
                self.inspect_manifest()
            self.m[field] = original
        self.m["commands"][0]["exit_code"] = False
        with self.assertRaises(AssertionError):
            self.inspect_manifest()
    def test_gatechecker_command_rejected(self):
        self.m["commands"][-1]["argv"][-1] = "other"
        with self.assertRaises(AssertionError):
            self.inspect_manifest()


if __name__=='__main__': unittest.main()
