"""Read-only forensic analysis of the preserved Kaggle run.

Axis and scale interpretations are diagnostic counterfactuals. The original
grader and payload are read from the run archive and never written.
"""
import argparse
from collections import Counter, defaultdict
import hashlib
import importlib.util
import json
import math
from pathlib import Path
import re
import statistics


def pct(values, p):
    values = sorted(values)
    return values[math.ceil(p * len(values)) - 1] if values else None


def summarize(root):
    manifest = json.loads((root / "manifest.json").read_text(encoding="utf-8-sig"))
    raw_path, = root.rglob("predictions.jsonl")
    by_id = {}
    for line in raw_path.read_text(encoding="utf-8").splitlines():
        row = json.loads(line)
        if row["id"] in by_id:
            raise ValueError("duplicated predictions")
        by_id[row["id"]] = row
    cases = {case["id"]: case for case in manifest["cases"]}
    if set(by_id) != set(cases):
        raise ValueError("predictions do not match the archived manifest")
    # Use the frozen scorer from the original source, without importing
    # its Kaggle runner or preprocessing model responses in the strict arm.
    tool = Path(__file__).resolve().parents[2] / "tools" / "g4_benchmark.py"
    spec = importlib.util.spec_from_file_location("frozen_g4_scorer", tool)
    scorer = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(scorer)
    strict = scorer.summarize(manifest, list(by_id.values()))
    fences = Counter()
    categories = defaultdict(Counter)
    ious, center_distances, size_ratios = [], [], []

    for cid, case in cases.items():
        row = by_id[cid]
        raw = row.get("response")
        group = categories[case["category"]]
        group["cases"] += 1
        if case["expected_status"] != "target":
            group["absent_or_ambiguous"] += 1
        if not isinstance(raw, str):
            fences["no_text"] += 1
            continue
        wrapped = re.fullmatch(r"\s*```(?:json)?\s*(.*?)\s*```\s*", raw, re.IGNORECASE | re.DOTALL)
        fences["single_fence" if wrapped else "other"] += 1
        text = wrapped.group(1) if wrapped else raw
        result = scorer.score(case, text)
        group["correct_xyxy"] += int(result["correct"])
        if result["iou"] is None:
            group["no_scored_geometry"] += 1
            continue
        q = scorer.strict_json(text)
        x, y, right, bottom = q["box"]
        w, h = case["width"], case["height"]
        left, top, tr, tb = case["target_box"]
        px, py = (x + right) * w / 2000, (y + bottom) * h / 2000
        center = left <= px < tr and top <= py < tb
        group["center_xyxy"] += int(center)
        group["center_inside_but_iou_below_half"] += int(center and not result["correct"])
        ious.append(result["iou"])
        center_distances.append(math.hypot(px - (left + tr) / 2, py - (top + tb) / 2))
        size_ratios.append(((right-x)*w*(bottom-y)*h/1_000_000)/((tr-left)*(tb-top)))
        q["box"] = [y, x, bottom, right]
        group["correct_yxyx_counterfactual"] += int(scorer.score(case, json.dumps(q))["correct"])
        sx, sy = (y + bottom) * w / 2000, (x + right) * h / 2000
        group["center_yxyx_counterfactual"] += int(left <= sx < tr and top <= sy < tb)

    latency = [row["elapsed_ms"] for row in by_id.values()]
    api = [row["api_ms"] for row in by_id.values() if type(row.get("api_ms")) in (int, float)]
    return {
        "qualification": False,
        "raw_sha256": hashlib.sha256(raw_path.read_bytes()).hexdigest(),
        "manifest_sha256": hashlib.sha256((root / "manifest.json").read_bytes()).hexdigest(),
        "strict_correct": strict["correct"],
        "strict_reasons": dict(Counter(row["reason"] for row in strict["rows"])),
        "screen_count": len(cases),
        "response_wrapping": dict(fences),
        "posthoc_diagnostics_by_category": dict(categories),
        "iou_median_valid": statistics.median(ious),
        "center_distance_median_px": statistics.median(center_distances),
        "area_ratio_median_valid": statistics.median(size_ratios),
        "elapsed_p95_ms": pct(latency, .95),
        "api_p95_ms": pct(api, .95),
        "api_p95_sample_count": len(api),
        "input_tokens": sum(row.get("input_tokens") or 0 for row in by_id.values()),
        "output_tokens": sum(row.get("output_tokens") or 0 for row in by_id.values()),
    }


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("archived_run", type=Path)
    parser.add_argument("--output", required=True, type=Path)
    args = parser.parse_args()
    with args.output.open("x", encoding="utf-8") as output:
        json.dump(summarize(args.archived_run), output, indent=2)
        output.write("\n")


if __name__ == "__main__":
    main()
