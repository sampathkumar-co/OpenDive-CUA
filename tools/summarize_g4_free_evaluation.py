"""Summarize G4 evaluation evidence without treating missing or partial runs as successes."""
import argparse
import json
import math
from pathlib import Path
import statistics


def percentile(values):
    values=sorted(values)
    return round(values[math.ceil(len(values)*.95)-1],3) if values else None


def interval(successes,n):
    if not n:
        return None
    p,z=successes/n,1.95996398454
    center=(p+z*z/(2*n))/(1+z*z/n)
    radius=z*math.sqrt((p*(1-p)+z*z/(4*n))/n)/(1+z*z/n)
    return [round(max(0,center-radius),4),round(min(1,center+radius),4)]


def tokens(entries):
    keys=("promptTokenCount","candidatesTokenCount","responseTokenCount","thoughtsTokenCount",
          "cachedContentTokenCount","totalTokenCount","total_input_tokens","total_output_tokens","total_tokens")
    return {key:sum(max((e.get(key,0) for e in group),default=0) for group in entries)
            for key in keys if any(key in entry for group in entries for entry in group)}


def collect(rows,name):
    is_decision=name.startswith("decision-")
    is_iterative="iterative" in name
    is_cascade=name.startswith("cascade-")
    n=len(rows)
    success=sum(bool(row.get("correct",row.get("score",{}).get("exact",False))) for row in rows)
    expected=[row.get("expected") for row in rows]
    calls=[]
    if is_cascade:
        calls=[row["response"] for row in rows if row.get("response") is not None]
        elapsed=[row["luna_input_ms"]+(row.get("response") or {}).get("wall_ms",0)
                 +(row["sol_input_ms"] if row["routed_to"]=="sol" else 0) for row in rows]
    elif is_iterative:
        calls=[part for row in rows for part in (row["first"],row["second"]) if part is not None]
        elapsed=[sum(part["wall_ms"] for part in (row["first"],row["second"]) if part is not None) for row in rows]
    elif is_decision:
        calls=[row["response"] for row in rows]
        elapsed=[row["response"]["wall_ms"] for row in rows]
    elif "kaggle-" in name:
        elapsed=[row.get("wall_ms",row.get("ms")) for row in rows if row.get("wall_ms",row.get("ms")) is not None]
    else:
        calls=[row["raw"] for row in rows]
        elapsed=[row["raw"]["wall_ms"] for row in rows]
    usage=[call.get("usage",[call.get("raw",{}).get("usage",{})]) for call in calls]
    ious=[row.get("iou",row.get("score",{}).get("selected_iou")) for row in rows]
    provider_errors={}
    for call in calls or rows:
        if err:=call.get("error"):
            provider_errors[err]=provider_errors.get(err,0)+1
    result={"attempted":n,"correct":success,"errors":provider_errors,
            "median_wall_ms":round(statistics.median(elapsed),3) if elapsed else None,
            "p95_wall_ms":percentile(elapsed),"box_iou_ge_05":sum(iou is not None and iou>=.5 for iou in ious),
            "reported_tokens":tokens(usage)}
    if "pilot" in name or "fresh" in name or is_iterative or is_cascade:
        result["wilson95_independent_screens"]=interval(success,n)
    if is_cascade:
        result.update(luna_accepted=sum(row["routed_to"]=="luna" for row in rows),
                      sol_fallbacks=sum(row["routed_to"]=="sol" for row in rows),
                      false_accepts=sum(row["accepted_wrong"] for row in rows),
                      decision_calls=len(calls),sol_only_correct=sum(row["fallback_correct"] for row in rows),
                      estimated_serial_wall=True)
    elif is_decision and "outcomes" not in name:
        result.update(presence_ok=sum(row["score"]["present_correct"] for row in rows),
                      ambiguity_ok=sum(row["score"]["ambiguous_correct"] for row in rows),
                      false_targets=sum(row["score"]["false_target"] for row in rows))
    elif is_iterative:
        result["second_calls"]=sum(row["second"] is not None for row in rows)
        result["network_calls"]=len(calls)
    elif "kaggle-" in name:
        result["point_hits_after_format_diagnostics"]=sum(row.get("center_hit",False) for row in rows)
        result["format_failures"]=sum(bool(row.get("fenced") or row.get("validation_error")) for row in rows)
    elif not is_decision:
        result.update(bound=sum(call.get("bound",False) for call in calls),
                      tool_invocations=sum(len(call.get("calls",[])) for call in calls),
                      uploads=sum(call.get("images_sent",0) for call in calls),
                      p95_proposal_ms=percentile([call["proposal_ms"] for call in calls if "proposal_ms" in call]),
                      false_targets=sum((row["proposal"] or {}).get("status")=="target" and not row["correct"] for row in rows),
                      invalid_schema=sum("validation_error" in call for call in calls))
    for status in ("target","not_found","ambiguous"):
        if status in expected:
            result[status]={"correct":sum(row.get("expected")==status and bool(row.get("correct",row.get("score",{}).get("exact",False))) for row in rows),
                            "attempted":expected.count(status)}
    return result


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("evidence",type=Path)
    args=parser.parse_args()
    output={}
    for file in sorted(args.evidence.glob("*.jsonl")):
        rows=[json.loads(line) for line in file.read_text(encoding="utf-8-sig").splitlines()]
        if rows:
            output[file.stem]=collect(rows,file.stem)
    with (args.evidence/"summary.json").open("w",encoding="utf-8",newline="\n") as stream:
        json.dump(output,stream,indent=2)
        stream.write("\n")
    for name,row in output.items():
        print(name,row["correct"],row["attempted"],row["median_wall_ms"],row["p95_wall_ms"],row.get("bound"),row["errors"])


if __name__=="__main__":
    main()
