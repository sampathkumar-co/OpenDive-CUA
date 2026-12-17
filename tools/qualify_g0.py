"""Produce G0 evidence from two exact-revision CI build manifests, never from prior source revisions."""
import argparse
import hashlib
import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))
from tools.gatecheck import evaluate

def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()

def inspect(directory, revision, expected_os, contract_hash, lock_hash):
    if not __debug__:
        raise RuntimeError("qualification requires assertions enabled")
    manifest = directory / "manifest.json"
    m = json.loads(manifest.read_text(encoding="utf-8"))
    assert m["revision"] == revision and m["tracked_worktree_dirty"] is False
    assert m["os"].lower().startswith(expected_os)
    assert m["contract_sha256"] == contract_hash
    assert m["cargo_lock_tracked"] is True, "lockfile must be tracked"
    assert m["cargo_lock_sha256"] == lock_hash, "lockfile checkout digest mismatch"
    assert m["cargo_lock_committed_sha256"] == lock_hash, "committed lockfile digest mismatch"
    assert m["cargo_lock_final_sha256"] == lock_hash, "lockfile changed during tests"
    assert m["tracked_worktree_dirty_final"] is False, "tracked worktree changed during tests"
    entries = {c["label"]: c for c in m["commands"]}
    assert len(entries) == len(m["commands"])
    paths = [manifest]
    seen_paths = {manifest.resolve()}
    manifest_stat = manifest.stat()
    seen_objects = {(manifest_stat.st_dev, manifest_stat.st_ino)}
    logs = {}
    for label, c in entries.items():
        assert type(c["exit_code"]) is int and c["exit_code"] == 0, label
        rel = Path(c["path"])
        assert not rel.is_absolute() and ".." not in rel.parts, "nonrelative evidence path"
        p = directory / rel
        resolved = p.resolve()
        assert resolved.is_relative_to(directory.resolve()) and p.is_file() and not p.is_symlink(), "invalid evidence log"
        assert resolved not in seen_paths, "duplicate resolved command log paths"
        seen_paths.add(resolved)
        # Hash and parse the same bytes from a single open handle. Reject
        # hardlinked log aliases, not just alternate path spellings.
        import os
        with p.open("rb") as file:
            st = os.fstat(file.fileno())
            identity = (st.st_dev, st.st_ino)
            assert st.st_nlink == 1 and identity not in seen_objects, "aliased evidence object"
            seen_objects.add(identity)
            raw = file.read()
        assert hashlib.sha256(raw).hexdigest() == c["sha256"], label
        paths.append(p)
        logs[label] = raw.decode("utf-8", errors="replace")
    expected = {
        "rustc": ["rustc", "-Vv"],
        "cargo": ["cargo", "-V"],
        "release": ["cargo", "build", "--release", "--all-features", "--locked", "--offline"],
        "all_features": ["cargo", "test", "--all-targets", "--all-features", "--locked", "--offline", "--", "--nocapture"],
        "no_model": ["cargo", "test", "--all-targets", "--no-default-features", "--locked", "--offline", "--", "--nocapture"],
    }
    for label, argv in expected.items():
        assert entries[label]["argv"] == argv, f"unexpected {label} command"
    assert entries["gatechecker"]["argv"][1:] == ["-m", "unittest", "discover", "-s", "tests", "-p", "test_gatecheck.py", "-v"]
    assert len(set(c["path"] for c in entries.values())) == len(entries), "duplicate command log paths"
    def tests(label):
        # Count unique named successful tests, not nested child summary totals.
        s = re.sub(r"\x1b\[[0-9;]*m", "", logs[label])
        assert not re.search(r"\b[1-9]\d* failed\b|FAILED", s)
        return len(set(re.findall(r"^test (.+?) \.\.\. ok\s*$", s, re.M)))
    gate = re.search(r"Ran (\d+) tests?", logs["gatechecker"])
    assert gate and re.search(r"^OK\s*$", logs["gatechecker"], re.M)
    return min(tests("all_features"), tests("no_model")), int(gate.group(1)), paths

def main():
    p=argparse.ArgumentParser()
    p.add_argument("--linux",type=Path,required=True)
    p.add_argument("--windows",type=Path,required=True)
    p.add_argument("--revision",required=True)
    p.add_argument("--out",type=Path,required=True)
    p.add_argument("--contract",choices=("contract-v1.json","contract-development-v1.json"),default="contract-v1.json")
    a=p.parse_args()
    contract=json.loads((ROOT/"gates"/a.contract).read_text(encoding="utf-8"))
    ch=hashlib.sha256(json.dumps(contract,sort_keys=True,separators=(",",":")).encode()).hexdigest()
    lh=digest(ROOT/"Cargo.lock")
    l,lg,lp=inspect(a.linux,a.revision,"linux",ch,lh)
    w,wg,wp=inspect(a.windows,a.revision,"windows",ch,lh)
    artifacts=[]
    for kind, paths in [("linux_ci",lp),("windows_ci",wp)]:
        for f in paths:
            artifacts.append({"kind":kind,"path":str(f.resolve().relative_to(ROOT)),"sha256":digest(f)})
        f=paths[0]
        artifacts.append({"kind":"build_manifest","path":str(f.resolve().relative_to(ROOT)),"sha256":digest(f)})
    evidence={"version":1,"revision":a.revision,"contract_sha256":ch,"gates":{"G0":{"metrics":{
        "linux_all_features_pass":True,"windows_all_features_pass":True,
        "linux_offline_pass":True,"windows_offline_pass":True,
        "rust_tests_passed_linux":l,"rust_tests_passed_windows":w,
        "gatechecker_tests_passed":min(lg,wg),"lockfile_committed":True,"test_failures":0
    },"artifacts":artifacts}}}
    a.out.mkdir(parents=True,exist_ok=False)
    (a.out/"evidence.json").write_text(json.dumps(evidence,indent=2)+"\n",encoding="utf-8")
    results=evaluate(contract,evidence,ROOT,a.revision)
    (a.out/"gate-results.json").write_text(json.dumps(results,indent=2)+"\n",encoding="utf-8")
    print(json.dumps({"G0":results["G0"],"metrics":evidence["gates"]["G0"]["metrics"]},indent=2))
    return 0 if results["G0"]["status"]=="CRITERIA_MET" else 1

if __name__=="__main__":
    raise SystemExit(main())
