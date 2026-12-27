"""Development summary. Use private measurement files, never local model weights."""
import hashlib
import json
import math
import statistics
import sys
from pathlib import Path


def p95(rows):
    return round(sorted(rows)[math.ceil(.95 * len(rows)) - 1], 2) if rows else None


def report(file):
    path = Path(file)
    records = [json.loads(line) for line in path.read_text(encoding="utf-8").splitlines()]
    print(path.name, hashlib.sha256(path.read_bytes()).hexdigest())
    for row in records:
        if "query" not in row:
            print(row)
    for name, mode in sorted({(r["model"],r["mode"]) for r in records if "query" in r}):
        data = [r for r in records if r.get("model")==name and r.get("mode")==mode and "query" in r]
        detector = name.startswith("microsoft/")
        print(name, mode, "measured", len(data), "planned", 16 if detector else 24)
        print("cold ms", [round(r["ms"],2) for r in data if r["cold"] and "ms" in r],
              "peak MiB", round(max(r["peak_bytes"] for r in data) / 2**20))
        for region in (False,True):
            group = [r for r in data if r["region"]==region]
            timings = [r["ms"] for r in group if not r["cold"] and "ms" in r]
            print("region" if region else "full", "warm n",len(timings),
                  "median ms", round(statistics.median(timings),2) if timings else None, "p95 ms",p95(timings),
                  "errors",sum("error" in r for r in group))
            if detector:
                print("center recall",sum(r.get("covered",False) for r in group),"/",len(group))
            else:
                print("correct",sum(r.get("correct",False) for r in group),"/",len(group),
                      "false positives",sum(r.get("false_positive",False) for r in group),
                      "/",sum(r["expected"]!="target" for r in group))
            for category in sorted({r["category"] for r in group}):
                rows=[r for r in group if r["category"]==category]
                print(category,sum(r.get("covered" if detector else "correct",False) for r in rows),"/",len(rows))


if __name__ == "__main__":
    for file in sys.argv[1:]:
        report(file)

