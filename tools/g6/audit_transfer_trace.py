"""Audit retained G6 transfer records against the listing schema on the release."""
import argparse
import hashlib
import json
from pathlib import Path
from statistics import median


def digest(value):
    data = json.dumps(value, sort_keys=True, separators=(",", ":"), ensure_ascii=False).encode()
    return hashlib.sha256(data).hexdigest()


def inspect_trial(case, trial, variant):
    replay = variant == "variant"
    trace = trial["replay" if replay else "train"]
    if trace["exit"] != 0 or len(trace["rows"]) != len(case["ops"]) + 2:
        return False
    bindings = case[variant]
    steps = [{"type": operation, "path": bindings[slot]} for operation, slot in case["ops"]]
    first, *actions, last = trace["rows"]
    if first != {"plan": {"version": 1, "steps": steps},
                 "source": "skill_replay" if replay else "skill_training"}:
        return False
    filename = Path(bindings["document"]).name
    for index, (row, step) in enumerate(zip(actions, steps, strict=True), start=1):
        observation = ({"entries": [filename], "unsupported": 0}
                       if step["type"] == "list" else {"exists": True})
        if row.get("step") != index or row.get("ok") is not True:
            return False
        if row.get("observation_sha256") != digest(observation):
            return False
    return last.get("learned") is (not replay) and last.get("model_calls") == 0


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("artifact", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    transfer = args.artifact / "transfer"
    cases = json.loads((transfer / "frozen-cases.json").read_text(encoding="utf-8-sig"))
    trials = [json.loads(line) for line in
              (transfer / "trials.jsonl").read_text(encoding="utf-8-sig").splitlines()]
    original = json.loads((transfer / "summary.json").read_text(encoding="utf-8-sig"))
    ids = [case["id"] for case in cases]
    if len(set(ids)) != 100 or len(ids) != 100 or [row["id"] for row in trials] != ids:
        raise ValueError("Missing, duplicate or reordered declared cases")
    matched = []
    for case, trial in zip(cases, trials, strict=True):
        train_ok = inspect_trial(case, trial, "training")
        replay_ok = inspect_trial(case, trial, "variant")
        handles = [trace["rows"][-1].get("handle") if trace["rows"] else None
                   for trace in (trial["train"], trial["replay"])]
        same_handle = handles[0] is not None and handles[0] == handles[1]
        matched.append({"id": case["id"], "train_ok": train_ok, "replay_ok": replay_ok,
                        "same_handle": same_handle})
    result = {"artifact_identity": json.loads((args.artifact / "revision.json").read_text(encoding="utf-8-sig")),
              "raw_trace_sha256": hashlib.sha256((transfer / "trials.jsonl").read_bytes()).hexdigest(),
              "original_summary": original, "predeclared_trials": len(matched),
              "verified_training": sum(row["train_ok"] for row in matched),
              "verified_replay": sum(row["replay_ok"] and row["same_handle"] for row in matched),
              "training_wall_median_ms": median(row["train"]["elapsed_ms"] for row in trials),
              "replay_wall_median_ms": median(row["replay"]["elapsed_ms"] for row in trials),
              "warm_speedup_qualification": None, "model_call_reduction_qualification": None,
              "scope": "Post-hoc audit of unchanged generated workspace traces. Listing includes unsupported=0.",
              "rows": matched}
    with args.output.open("x", encoding="utf-8", newline="\n") as output:
        json.dump(result, output, indent=2)
        output.write("\n")
    print(json.dumps({key: result[key] for key in
                      ("verified_training", "verified_replay", "predeclared_trials",
                       "training_wall_median_ms", "replay_wall_median_ms")}))
    return 0 if result["verified_training"] == result["verified_replay"] == len(matched) else 1


if __name__ == "__main__":
    raise SystemExit(main())
