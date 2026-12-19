"""Run the unchanged owned WGC pulse fixture with a separate DXGI timing observer."""
import argparse
import os
from pathlib import Path
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools"))
from test_g4_fullhd_watch import run


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("opendive", type=Path)
    parser.add_argument("dxgi_timing", type=Path)
    parser.add_argument("timing_output", type=Path)
    args = parser.parse_args()
    if os.environ.get("OPENDIVE_PHYSICAL_VALIDATION") != "1":
        parser.error("requires an attended run on the physical Windows desktop")
    exe = args.opendive.resolve(strict=True)
    timing = args.dxgi_timing.resolve(strict=True)
    # Keep independent raw sources. The observer does not see the producer state
    # or WGC tiles, and records only output-level timing.
    with args.timing_output.open("x", encoding="utf-8") as output:
        with subprocess.Popen(
            [str(timing), str(os.getpid())], stdout=output, stderr=subprocess.STDOUT
        ) as observer:
            try:
                run(exe, continuous=True, sustained=True, check_events=True)
            finally:
                try:
                    code = observer.wait(timeout=16)
                except subprocess.TimeoutExpired:
                    observer.terminate()
                    observer.wait(timeout=5)
                    code = observer.returncode
                print(f"DXGI_METADATA_EXIT {code}", flush=True)


if __name__ == "__main__":
    main()
