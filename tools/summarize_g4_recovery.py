"""Summarize bounded G4 recovery runs and distinguish strict scoring from diagnostics."""
import argparse
import gzip
import json
import math
from pathlib import Path
import re
import statistics


def measures(values):
    seq=sorted(value for value in values if value is not None)
    if not seq:
        return {}
    return {f"p{p}":round(seq[math.ceil(p*len(seq)/100)-1],3) for p in (50,95,99)}


def confidence(hits,n):
    if not n:
        return None
    rate=hits/n
    z=1.959963984540
    center=(rate+z*z/(2*n))/(1+z*z/n)
    radius=z*math.sqrt((rate*(1-rate)+z*z/(4*n))/n)/(1+z*z/n)
    return [round(max(0,center-radius),4),round(min(1,center+radius),4)]


def read(path):
    if path.is_file():
        with path.open(encoding="utf-8-sig") as source:
            return [json.loads(line) for line in source]
    archive=path.with_suffix(path.suffix+".gz")
    if archive.is_file():
        with gzip.open(archive,"rt",encoding="utf-8-sig") as source:
            return [json.loads(line) for line in source]
    return []


def recall(rows):
    result={"screens":len(rows),"native_tiles":sum(row["tiles"] for row in rows)}
    for tier in ("legacy","expanded"):
        times=[time for row in rows for time in row[tier]["tile_wall_ms"]]
        hits=sum(row[tier]["best_iou"]>=.5 for row in rows)
        result[tier]={"iou_ge_05":hits,"confidence95":confidence(hits,len(rows)),
                      "budget128_hits":sum(row[tier]["best_iou_128"]>=.5 for row in rows),
                      "text_hits":sum(row[tier]["best_iou"]>=.5 for row in rows if row["type"]=="text"),
                      "icon_hits":sum(row[tier]["best_iou"]>=.5 for row in rows if row["type"]=="icon"),
                      "first_tile_ms":times[0],"warm_tile_ms":measures(times[1:]),
                      "unique_proposals_median":statistics.median(len(row[tier]["candidates"]) for row in rows)}
    result["review_stages_ms_per_screen"]={
        stage:measures(row["expanded_stage_totals"].get(f"{stage}_us",0)/1000 for row in rows)
        for stage in ("decode","shape","ocr","total")}
    result["ocr_unavailable_tiles"]=sum(row["expanded_stage_totals"].get("ocr_unavailable",0) for row in rows)
    result["end_to_end_both_collectors_ms"]=measures(row["wall_ms"] for row in rows)
    return result


def diagnostic(row):
    raw=row.get("raw_text")
    if not isinstance(raw,str):
        return False
    if fenced:=re.fullmatch(r"\s*\x60\x60\x60(?:json)?\s*(.*?)\s*\x60\x60\x60\s*",raw,re.S|re.I):
        raw=fenced.group(1)
    try:
        proposed=json.loads(raw)
    except ValueError:
        return False
    if not isinstance(proposed,dict) or proposed.get("status") not in ("target","found"):
        return False
    x,y=proposed.get("x"),proposed.get("y")
    if type(x) is not int or type(y) is not int or not (0<=x<1000 and 0<=y<1000):
        return False
    # Original dimensions are used even on resized payloads because
    # normalized axes are invariant to resizing, up to pixel rounding.
    w,h=row["original_dimensions"]
    left,top,right,bottom=row["reference"]
    return left<=x*w/1000<right and top<=y*h/1000<bottom


def wire(rows,originals):
    result={}
    for arm in sorted({row["arm"] for row in rows}):
        eligible=[row for row in rows if row["arm"]==arm]
        hits=sum(row["correct"] for row in eligible)
        result[arm]={"planned":len(eligible),"correct":hits,"confidence95":confidence(hits,len(eligible)),
                     "bound":sum(row.get("transport",{}).get("bound",False) for row in eligible),
                     "wire_bytes":measures(row.get("bytes") for row in eligible),
                     "image_tokens":sorted({detail["tokenCount"] for row in eligible
                         for usage in row.get("transport",{}).get("usage",[])
                         for detail in usage.get("promptTokensDetails",[]) if detail["modality"]=="IMAGE"}),
                     "preparation_ms":measures(row.get("preparation_ms") for row in eligible),
                     "model_wall_ms":measures(row.get("wall_ms") for row in eligible),
                     "after_prompt_ms":measures(row.get("transport",{}).get("proposal_ms") for row in eligible),
                     "provider_errors":[row["transport"]["error"] for row in eligible if row.get("transport",{}).get("error")],
                     "geometry_only_diagnostic":sum(diagnostic({**row,"original_dimensions":originals[row["case"]]})
                                      for row in eligible if row["case"] in originals)}
    return result


def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("output",type=Path)
    p.add_argument("pilot_manifest",type=Path)
    args=p.parse_args()
    o=args.output
    manifest=json.loads(args.pilot_manifest.read_text(encoding="utf-8-sig"))
    originals={case["id"]:case["img_size"] for case in manifest["cases"]}
    summary={}
    for kind in ("pilot","fresh"):
        data=read(o/f"native-{kind}-recall.jsonl")
        if data:
            summary[f"native_{kind}"]=recall(data)
    wires={f.stem:read(f) for f in sorted(o.glob("*-wire*.jsonl"))}
    summary["wire"]={name:wire(rows,originals) for name,rows in wires.items() if rows}
    baseline={(r["case"],r["arm"]):r["wire_sha256"] for r in wires.get("gemini-4-live-wire",[]) if r.get("wire_sha256")}
    summary["wire_digest_matches"]={name:sum(baseline.get((r["case"],r["arm"]))==r["wire_sha256"]
        for r in rows if r.get("wire_sha256")) for name,rows in wires.items() if rows}
    for name in ("supervised-dry-bound","supervised-physical"):
        stories=[]
        for row in read(o/f"{name}.jsonl"):
            events=row["events"]
            proposed=next((event for event in events if event.get("event")=="visual_workflow_review"),{})
            verified=next((event["result"] for event in events if event.get("event")=="visual_workflow_verified"),{})
            fields=("case","status","wall_ms","observed_row","observed_clicks","stale_injected","diagnostics")
            stories.append({**{key:row[key] for key in fields},"perception_us":proposed.get("perception_us"),
                            "inference_us":proposed.get("review",{}).get("inference_us"),
                            "transport_report_us":proposed.get("review",{}).get("response_headers_us"),
                            "verified":verified.get("verified"),"dispatched":verified.get("input_dispatched"),
                            "dispatch_us":verified.get("dispatch_us"),"witness_verified":verified.get("visible_witness_verified"),
                            "capture_us":verified.get("capture_us"),"outcome_verification_us":verified.get("verify_us")})
        if stories:
            summary[name]=stories
    (o/"summary.json").write_text(json.dumps(summary,indent=2)+"\n",encoding="utf-8",newline="\n")
    for name in ("native_pilot","native_fresh","wire","wire_digest_matches","supervised-physical"):
        if name in summary:
            print(name,json.dumps(summary[name]))


if __name__=="__main__":
    main()
