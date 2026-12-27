"""Diagnose detector coverage and semantic ranking from private recorded inference."""
import json
import sys
from collections import Counter, defaultdict
from pathlib import Path


def contains(box, x, y):
    left, top, right, bottom = box
    return left <= x < right and top <= y < bottom


def analyze(rows):
    groups = defaultdict(Counter)
    for row in rows:
        if "query" not in row:
            continue
        counts = groups[(row["side"], row["layout"], row["region"])]
        counts["total"] += 1
        if "error" in row:
            counts["errors"] += 1
            continue
        candidates = row["boxes"]
        scores = row["scores"]
        if len(candidates) != len(scores):
            raise ValueError("candidate/score count mismatch")
        if row["box"] is None:
            counts["negative"] += 1
            counts["negative_before_gate"] += bool(scores)
            counts["negative_after_gate"] += bool(row["negative_proposed"])
            continue
        counts["positive"] += 1
        offset_x, offset_y = row["offset"]
        hits = []
        for left, top, right, bottom, _ in candidates:
            x = offset_x + int((left + right) / 2)
            y = offset_y + int((top + bottom) / 2)
            hits.append(contains(row["box"], x, y))
        if not any(hits):
            counts["missing_candidate"] += 1
        elif not hits[max(range(len(scores)), key=scores.__getitem__)]:
            counts["misranked"] += 1
        elif row["point"] is None:
            counts["correct_rank_rejected"] += 1
        else:
            counts["accepted_correct"] += 1
        counts["accepted_wrong"] += row["point"] is not None and not row["hit"]
    return groups


if __name__ == "__main__":
    rows = [json.loads(line) for line in Path(sys.argv[1]).read_text(encoding="utf-8").splitlines()]
    for (side, layout, crop), counts in sorted(analyze(rows).items()):
        print(json.dumps(dict(side=side, layout=layout, crop=crop, **counts)))
