import collections,json,math,pathlib,sys
base=pathlib.Path(sys.argv[1])
manifest=json.loads((pathlib.Path(__file__).parent/"manifest.json").read_text())
metadata=json.loads((base/"run-metadata.json").read_text(encoding="utf8"))
assert metadata["planned"]==150 and metadata["qualification"] is False
expected={(a["id"],rep,g["id"]) for a in manifest["apps"] for rep in range(1,4) for g in a["goals"]}
assert len(expected)==150
rows={}
for path in base.glob("holdout-*/*/trials.jsonl"):
    app=path.parent.parent.name.removeprefix("holdout-")
    for line in path.read_text().splitlines():
        row=json.loads(line)
        key=(app,int(path.parent.name),row["goal"])
        assert app==row["app"] and key in expected and key not in rows
        assert row["executor_commit"]==metadata["revision"] and row["binary_sha256"]==metadata["binary_sha256"] and int(row["rep"])==key[1]
        rows[key]=row
times=sorted(t for r in rows.values() for t in r["dispatch_us"])
scores=collections.Counter(k[0] for k,r in rows.items() if r["verified"] and r["owned_process_cleanup"] and not r["false_success"])
result=dict(planned=len(expected),received=len(rows),missing=len(expected-rows.keys()),verified=sum(scores.values()),
  per_app={a["id"]:scores[a["id"]] for a in manifest["apps"]},
  failures=dict(collections.Counter(r.get("phase","cleanup") for r in rows.values() if not r["verified"] or not r["owned_process_cleanup"])),
  false_successes=sum(r["false_success"] for r in rows.values()),dispatch_samples=len(times),
  dispatch_p95_us=times[math.ceil(len(times)*.95)-1] if times else None,
  cleanup_failures=sum(not r["owned_process_cleanup"] for r in rows.values()),
  revision=metadata["revision"],binary_sha256=metadata["binary_sha256"],qualification=False,scope="published recovery transfer replay; separate stale selector and G1 evidence required")
(base/"aggregate.json").write_text(json.dumps(result,indent=2),encoding="utf8")
print("G2_RECOVERY_REPLAY_RESULT",json.dumps(result),flush=True)
if result["missing"] or result["verified"]<143 or result["false_successes"] or result["cleanup_failures"] or not times or result["dispatch_p95_us"]>10000:
    sys.exit(1)
