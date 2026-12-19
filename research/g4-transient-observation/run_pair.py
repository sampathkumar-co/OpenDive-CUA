"""Run the unchanged owned WGC pulse fixture with a separate DXGI timing observer."""
import argparse
import json
import os
from pathlib import Path
import subprocess
import sys
from time import perf_counter_ns

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools"))
import test_g4_fullhd_watch as pulse_fixture


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("opendive", type=Path)
    parser.add_argument("dxgi_timing", type=Path)
    parser.add_argument("timing_output", type=Path)
    parser.add_argument("--pulse-pixels", action="store_true",
                        help="sample only the approved fixture's fixed pulse and white reference points")
    args = parser.parse_args()
    if os.environ.get("OPENDIVE_PHYSICAL_VALIDATION") != "1":
        parser.error("requires an attended run on the physical Windows desktop")
    exe = args.opendive.resolve(strict=True)
    timing = args.dxgi_timing.resolve(strict=True)
    # The frozen probe paints, then sends a scoped state notification for each
    # pulse edge. Record the notification issue time on the same QPC clock as
    # DXGI. This observes the producer program, without inspecting display pixels.
    state_edges_ns = []
    original_notify = pulse_fixture.u.NotifyWinEvent

    def notify(event, hwnd, object_id, child_id):
        if event == 0x800A:
            state_edges_ns.append(perf_counter_ns())
        original_notify(event, hwnd, object_id, child_id)

    marker_path = args.timing_output.with_suffix(".producer.json")
    with marker_path.open("x", encoding="utf-8") as markers:
        try:
            pulse_fixture.u.NotifyWinEvent = notify
            # Separate raw sources. DXGI has no producer or WGC information.
            with args.timing_output.open("x", encoding="utf-8") as output:
                command = [str(timing), str(os.getpid())]
                if args.pulse_pixels:
                    command.append("--pulse-pixels")
                with subprocess.Popen(command, stdout=output, stderr=subprocess.STDOUT) as observer:
                    try:
                        pulse_fixture.run(exe, continuous=True, sustained=True, check_events=True)
                    finally:
                        try:
                            code = observer.wait(timeout=16)
                        except subprocess.TimeoutExpired:
                            observer.terminate()
                            observer.wait(timeout=5)
                            code = observer.returncode
                        print(f"DXGI_OBSERVER_EXIT {code}", flush=True)
        finally:
            pulse_fixture.u.NotifyWinEvent = original_notify
            json.dump({
                "source": "producer pulse-edge state notification after paint",
                "clock": "Windows performance counter, nanoseconds",
                "edge_times_ns": state_edges_ns,
                "expected_edges": 2 * len(pulse_fixture.PULSES),
                "pulses": [{"tile": [x, y], "producer_periods": periods}
                           for x, y, periods in pulse_fixture.PULSES],
                "pixel_evidence": False,
            }, markers)
            markers.write("\n")



if __name__ == "__main__":
    main()
