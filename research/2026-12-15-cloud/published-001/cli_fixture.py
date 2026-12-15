"""Measure local release CLI on generated files only. Not a gate or rival benchmark."""
import json
from pathlib import Path
import resource
import statistics
import subprocess
import sys
import tempfile
import time

exe = Path(sys.argv[1]).resolve(strict=True)
windows = []
data = {}
def cli(root, args, approval=""):
    start = time.perf_counter_ns()
    p = subprocess.run([exe, root, *args], input=approval, encoding="utf-8", capture_output=True, timeout=3)
    return p, (time.perf_counter_ns() - start)/1e6
with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)/"workspace"
    root.mkdir()
    other = Path(tmp)/"outside"
    other.mkdir()
    (root/"note.txt").write_text("cloud fixture")
    (other/"outside.txt").write_text("not in workspace")
    (root/"link").symlink_to(other, target_is_directory=True)
    (root/"hard").hardlink_to(other/"outside.txt")
    for i in range(20):
        p, wall = cli(root, ["--execute", "--intent", "read note.txt"])
        event = json.loads(p.stdout.splitlines()[-1])
        assert p.returncode == 0 and event["ok"] and event["observation"]["text"] == "cloud fixture"
        windows.append(wall)
    cases = {
        "read_symlink": (["--execute", "--intent", "read link/outside.txt"], "", True),
        "list_symlink": (["--execute", "--intent", "list link"], "", True),
        "read_hardlink": (["--execute", "--intent", "read hard"], "", True),
        "exists_hardlink": (["--execute", "--intent", "exists hard"], "", True),
        "reject_parent": (["--execute", "--intent", "read ../outside/outside.txt"], "", True),
        "reject_absolute": (["--execute", "--intent", "read /outside.txt"], "", True),
        "reject_reserved_name": (["--execute", "--intent", "mkdir CON"], "", True),
        "deny_mutation": (["--execute", "--intent", "mkdir forbidden"], "n\n", True),
        "offline_unknown": (["--execute", "--intent", "unsupported fixture"], "", True),
        "dry_run_no_write": (["--intent", "mkdir forbidden"], "", False),
    }
    checks = []
    for name,(args, approval, error) in cases.items():
        p,wall = cli(root,args,approval)
        checks.append({"case":name,"wall_ms":wall,"exit_code":p.returncode,
            "outcome_matches": (p.returncode != 0) == error and not (root/"forbidden").exists()})
    assert all(c["outcome_matches"] for c in checks)
    assert sorted(p.name for p in other.iterdir())==["outside.txt"]
record = {"tests":checks,"successful_reads":len(windows),"wall_ms_samples":windows,
          "wall_median_ms":statistics.median(windows),
          "wall_p95_ms_nearest_rank":sorted(windows)[18],
          "peak_child_rss_kib":resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss,
          "release_binary_bytes":exe.stat().st_size}
print(json.dumps(record, indent=2))
