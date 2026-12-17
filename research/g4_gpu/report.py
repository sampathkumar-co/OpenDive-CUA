"""Report development-only results from the private G4 notebook."""
import json
import math
import statistics
import sys
from pathlib import Path


def parse_raw(raw):
    """Recheck recorded generations without loading any ML dependencies."""
    if not raw:
        return None
    try:
        p = json.loads(raw.strip().removeprefix("```json").removesuffix("```").strip())
    except ValueError:
        return None
    if not isinstance(p, dict) or set(p) != {"status", "point", "confidence"}:
        return None
    if type(p["confidence"]) not in (float, int) or not 0 <= p["confidence"] <= 1:
        return None
    coords = p["point"]
    if p["status"] == "target":
        if not isinstance(coords, list) or len(coords) != 2:
            return None
        if not all(type(i) is int and 0 <= i <= 1000 for i in coords):
            return None
    elif p["status"] not in ("ambiguous", "uncertain", "not_found") or coords is not None:
        return None
    return p


def summarize(path):
    rows = [json.loads(line) for line in Path(path).read_text().splitlines()]
    groups = {}
    for row in rows:
        if "model" not in row:
            print(row)
            continue
        key = row["model"], row["revision"], row["mode"]
        groups.setdefault(key, [])
        if "load_error" in row:
            print(key, row["load_error"])
        if "query" in row:
            groups[key].append(row)
    for key, cases in groups.items():
        print(*key)
        seen = set()
        for row in cases:
            cid = row["query"], row["scale"], tuple(row["offset"])
            if cid in seen:
                raise ValueError("duplicate case")
            seen.add(cid)
            p = row.get("proposal")
            decoded = parse_raw(row.get("raw"))
            if (decoded is None) != (p is None) or (decoded and any(decoded[k] != p[k] for k in decoded)):
                raise ValueError("recorded proposal differs from raw generation")
            correct = False
            if p:
                if any(p[k] != row[k] for k in ("model","revision","png_sha256")):
                    raise ValueError("proposal binding mismatch")
                if p["status"] == row["expected"]:
                    if p["status"] == "target":
                        x,y = [o + min(n-1,i*n//1000) for o,n,i in
                               zip(row["offset"],row["size"],p["point"],strict=True)]
                        l,t,r,b = row["box"]
                        correct = l<=x<r and t<=y<b
                    else:
                        correct = True
            if correct != row["correct"]:
                raise ValueError("inconsistent scoring")
        total = 16 if any(r['size']==[1280,720] for r in cases) else 12
        if len(cases) != total:
            print("Incomplete",len(cases),"/",total)
            continue
        for name, selected in [
            ("all", cases),
            ("original cases", [r for r in cases if r["size"]!=[1280,720]]),
            ("audio", [r for r in cases if r["size"]==[1280,720]]),
            ("valid schema", [r for r in cases if "proposal" in r]),
            ("point", [r for r in cases if r["expected"]=="target"]),
            ("dense", [r for r in cases if r["query"]=="File 37"]),
            ("crop", [r for r in cases if any(r["offset"])]),
            ("icon", [r for r in cases if r["query"]=="search icon"]),
            ("high DPI", [r for r in cases if r["scale"]==2]),
            ("ambiguous", [r for r in cases if r["expected"]=="ambiguous"]),
            ("absent", [r for r in cases if r["expected"]=="not_found"]),
        ]:
            if name == "valid schema":
                print(name,len(selected),"/",len(cases))
                continue
            if not selected:
                continue
            print(name, sum(r["correct"] for r in selected), "/",len(selected))
        times = sorted(r["ms"] for r in cases if "ms" in r)
        if times:
            print("timed",len(times),"median / p95 ms",round(statistics.median(times),1),
                  round(times[math.ceil(.95*len(times))-1],1),
                  "peak allocated MiB",round(max(r.get("peak_bytes",0) for r in cases)/2**20))


if __name__=="__main__":
    summarize(sys.argv[1])
