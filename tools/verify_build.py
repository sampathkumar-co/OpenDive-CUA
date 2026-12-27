"""Collect raw, revision-bound build and benchmark logs. Does not qualify gates."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import subprocess
import sys
import time

ROOT = Path(__file__).resolve().parents[1]


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def git(*args):
    return subprocess.check_output(["git", *args], cwd=ROOT, text=True).strip()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", required=True, type=Path)
    parser.add_argument("--contract", choices=("contract-v1.json","contract-development-v1.json"), default="contract-v1.json")
    parser.add_argument("--benchmark-runs", type=int, default=5, choices=range(1, 21))
    args = parser.parse_args()
    out = args.out.resolve()
    # Refuse to overwrite earlier experiments.
    out.mkdir(parents=True, exist_ok=False)
    lock = ROOT / "Cargo.lock"
    contract = ROOT / "gates" / args.contract
    lock_tracked = bool(git("ls-files", "--", "Cargo.lock"))
    committed_lock = subprocess.check_output(["git", "show", "HEAD:Cargo.lock"], cwd=ROOT)
    committed_lock_hash = hashlib.sha256(committed_lock).hexdigest()
    info = {
        "revision": git("rev-parse", "HEAD"),
        "tracked_worktree_dirty": bool(git("status", "--porcelain", "--untracked-files=no")),
        "cargo_lock_tracked": lock_tracked,
        "cargo_lock_committed_sha256": committed_lock_hash,
        "cargo_lock_sha256": sha(lock) if lock.is_file() else None,
        "contract_sha256": hashlib.sha256(json.dumps(
            json.loads(contract.read_text(encoding="utf-8")),
            sort_keys=True, separators=(",", ":")
        ).encode()).hexdigest(),
        "os": platform.platform(),
        "machine": platform.machine(),
        "python": platform.python_version(),
        "logical_cpus": os.cpu_count(),
        "commands": [],
    }
    if info["tracked_worktree_dirty"] or not lock_tracked or not lock.is_file():
        raise SystemExit("refusing non-reproducible source checkout")
    if lock.read_bytes() != committed_lock:
        raise SystemExit("Cargo.lock checkout bytes differ from the committed blob; check .gitattributes")
    env = {**os.environ, "CARGO_NET_OFFLINE": "true", "PYTHONDONTWRITEBYTECODE": "1"}
    steps = [
        ("rustc", ["rustc", "-Vv"]),
        ("cargo", ["cargo", "-V"]),
        ("release", ["cargo", "build", "--release", "--all-features", "--locked", "--offline"]),
        ("all_features", ["cargo", "test", "--all-targets", "--all-features", "--locked", "--offline", "--", "--nocapture"]),
        ("no_model", ["cargo", "test", "--all-targets", "--no-default-features", "--locked", "--offline", "--", "--nocapture"]),
        ("gatechecker", [sys.executable, "-m", "unittest", "discover", "-s", "tests", "-p", "test_gatecheck.py", "-v"]),
    ]
    # Development packaging evidence uses the same locked release executable.
    # It is unsigned and is not G8 qualification or installation evidence.
    steps.append(("package_unit", [sys.executable, "-m", "unittest", "discover", "-s", "tests", "-p", "test_release_package.py", "-v"]))
    if sys.platform == "win32":
        steps.append(("package_windows", [sys.executable, "tools/package_windows.py", "--exe", "target/release/opendive.exe", "--output", str(out / "OpenDive-development.zip"), "--revision", info["revision"]]))
    steps += [(f"bench_{i:02}", ["cargo", "run", "--release", "--example", "bench", "--locked", "--offline"])
              for i in range(1, args.benchmark_runs + 1)]
    for label, command in steps:
        log = out / (label + ".txt")
        start = time.monotonic()
        with log.open("xb") as file:
            try:
                status = subprocess.run(command, cwd=ROOT, env=env, stdout=file,
                                        stderr=subprocess.STDOUT, check=False).returncode
            except OSError as exc:
                file.write((str(exc) + "\n").encode())
                status = 127
        record = {"label": label, "argv": command, "exit_code": status,
                  "seconds": round(time.monotonic() - start, 6),
                  "path": log.name, "sha256": sha(log)}
        info["commands"].append(record)
        print(f"{label}: exit={status}, {record['seconds']:.3f}s", flush=True)
        if status != 0:
            print(log.read_text(encoding="utf-8", errors="replace")[-16000:], flush=True)
        (out / "manifest.json").write_text(json.dumps(info, indent=2) + "\n", encoding="utf-8")
    info["cargo_lock_final_sha256"] = sha(lock)
    info["tracked_worktree_dirty_final"] = bool(git("status", "--porcelain", "--untracked-files=no"))
    (out / "manifest.json").write_text(json.dumps(info, indent=2) + "\n", encoding="utf-8")
    if info["cargo_lock_final_sha256"] != committed_lock_hash or info["tracked_worktree_dirty_final"]:
        raise SystemExit("tracked checkout changed during verification")
    return 0 if all(c["exit_code"] == 0 for c in info["commands"]) else 1


if __name__ == "__main__":
    sys.exit(main())
