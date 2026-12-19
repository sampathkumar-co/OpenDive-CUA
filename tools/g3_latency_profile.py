"""Audit untouched --reuse workflow output. Retain all failures and cold actions."""
from collections import defaultdict
import json
import math
from pathlib import Path
import sys


def p95(samples):
    return sorted(samples)[math.ceil(.95 * len(samples)) - 1] if samples else None


def summary(path):
    groups = defaultdict(lambda: defaultdict(list))
    trials, failed, batches = [], [], []
    result = None
    for line in Path(path).read_text(encoding="utf-8").splitlines():
        key, _, text = line.partition(" ")
        if key not in {"G3_REUSE_OPERATION", "G3_REUSE_TRIAL", "G3_REUSE_BATCH", "G3_REUSE_RESULT"}:
            continue
        item = json.loads(text)
        if key == "G3_REUSE_OPERATION":
            obs = item["observation"]
            # A residual includes scheduling, broker processing and serialization.
            # Route callbacks overlap dispatch or verification. Never subtract them.
            residual = item["broker_us"] - obs["verified_us"] - sum(
                item[field] for field in ("browser_start_us", "context_start_us", "context_close_us"))
            for group in ("all", obs["type"]):
                for field in ("dispatch_us", "prepare_us", "verify_us", "verified_us", "route_us"):
                    groups[group][field].append(obs[field])
                groups[group]["broker_us"].append(item["broker_us"])
                groups[group]["broker_residual_us"].append(residual)
                for field in ("browser_start_us", "context_start_us", "context_close_us"):
                    if item[field]:
                        groups[group][field].append(item[field])
        elif key == "G3_REUSE_TRIAL":
            trials.append(item)
            if not item["verified"]:
                failed.append(item)
        elif key == "G3_REUSE_BATCH":
            batches.append(item["returncode"])
        else:
            result = item
    groups = {name: {"n": len(g["dispatch_us"]), **{k: p95(v) for k, v in g.items()}}
              for name, g in groups.items()}
    if result is None or not trials or not batches or "all" not in groups:
        raise ValueError("incomplete workflow log")
    if (groups["all"]["dispatch_us"] != result["dispatch_p95_us"]
            or groups["all"]["n"] != result["completed_operations"]
            or len(trials) != result["trials"]):
        raise ValueError("workflow summary inconsistent with raw records")
    return dict(original_result=result, failed_trials=failed, batch_exit_codes=batches,
                p95_microseconds=groups)


if __name__ == "__main__":
    data = summary(sys.argv[1])
    print(json.dumps(data, indent=2))
    sys.exit(int(bool(data["failed_trials"]) or any(code != 0 for code in data["batch_exit_codes"])
                 or data["original_result"]["verified"] != data["original_result"]["trials"]))
