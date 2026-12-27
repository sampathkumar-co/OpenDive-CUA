"""Prepare a candidate G9 task catalog and analyze complete real paired traces."""
import argparse
from collections import defaultdict
import hashlib
import json
import math
from pathlib import Path
import random
import statistics


SYSTEMS=("OpenDive","Skydive")
FAMILIES={
    "unfamiliar": (
        ("owned inventory", "Set the replenishment limit to {value} for the specified record", "inventory_limit"),
        ("owned layout editor", "Change the selected print layout to the specified paper orientation", "paper_orientation"),
        ("desktop issue editor", "Assign the displayed issue to the specified team without closing it", "issue_assignment"),
        ("owned invoice viewer", "Select the specified invoice and expose its reconciliation details", "invoice_details"),
        ("owned schedule editor", "Mark the exception in the specified shift as locally reviewed", "shift_review"),
    ),
    "repetitive_business": (
        ("owned browser ledger", "Enter the approved adjustment for the specified batch without submitting it", "adjustment_draft"),
        ("owned records form", "Copy the approved workspace reference into the specified record field", "reference_transfer"),
        ("owned warehouse dashboard", "Filter records to the specified warehouse and show its backlog", "warehouse_filter"),
        ("owned catalog editor", "Apply the specified status to all listed draft items", "bulk_draft_status"),
        ("desktop checklist", "Review the recorded exceptions and check off the specified completed items", "review_checklist"),
    ),
    "visual_only": (
        ("custom canvas toolbar", "Use the icon that fits the current view to the canvas", "zoom_to_fit"),
        ("custom canvas layers", "Toggle visibility for the highlighted layer using its icon", "layer_visibility"),
        ("custom canvas history", "Undo only the last fixture edit", "canvas_undo"),
        ("custom playback controls", "Pause the active clip without selecting another clip", "pause_clip"),
        ("custom graphical inspector", "Open the filter panel using the icon beside the selected column", "filter_panel"),
    ),
    "cross_application": (
        ("owned file and browser", "Use the selected local manifest to fill the owned review form", "manifest_form"),
        ("owned browser and editor", "Copy the reviewed case summary into the desktop draft", "case_draft"),
        ("owned editor and browser", "Enter the selected editor reference in the owned lookup and show the matching row", "reference_lookup"),
        ("owned editor and canvas", "Check the current settings text, then apply the specified layer visibility", "settings_canvas"),
        ("owned browser and file", "Read the specified fixture result and record it in the owned local draft", "result_draft"),
    ),
}


def catalog():
    tasks=[]
    for family,templates in FAMILIES.items():
        for fixture,instruction,oracle in templates:
            for variant in range(1,6):
                task_id=f"{oracle}-{variant:02}"
                value=20+3*variant
                tasks.append({"id":task_id,"family":family,"fixture":fixture,"variant":variant,
                    "instruction":instruction.format(value=value),
                    "reset_recipe":f"{oracle}/initial-{variant:02}",
                    "oracle_recipe":f"{oracle}/expected-{variant:02}",
                    "timeout_ms":120000})
    return {"version":1,"status":"draft_requires_identical_product_setup_and_independent_oracle_review",
        "systems":SYSTEMS,"repetitions":3,"tasks":tasks}


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def analyze(plan_path, ledger_path):
    plan=json.loads(plan_path.read_text(encoding="utf-8"))
    if plan.get("status")!="frozen_for_real_matched_runs":
        raise ValueError("the draft is preparation only; freeze the approved manifest before running either product")
    tasks={row["id"]:row for row in plan["tasks"]}
    if len(tasks)<100 or len(tasks)!=len(plan["tasks"]) or plan["repetitions"]<3:
        raise ValueError("insufficient matched tasks or repetitions")
    paired=defaultdict(dict)
    for line in ledger_path.read_text(encoding="utf-8").splitlines():
        row=json.loads(line)
        task=row["task"]
        rep=row["repetition"]
        system=row["system"]
        if task not in tasks or type(rep) is not int or not 1<=rep<=plan["repetitions"] or system not in SYSTEMS:
            raise ValueError("unexpected observation identity")
        if system in paired[task,rep] or row.get("plan_sha256")!=digest(plan_path):
            raise ValueError("duplicate observation or mismatched frozen manifest")
        if type(row["verified"]) is not bool or row["outcome"] not in {"success","wrong","timeout","refused","error"} or (
                row["verified"]!=(row["outcome"]=="success")):
            raise ValueError("missing verified independent outcome")
        t=row["wall_ms"]
        timeout=tasks[task]["timeout_ms"]
        if type(t) not in (int,float) or not math.isfinite(t) or not 0<t<=timeout:
            raise ValueError("invalid or unbounded wall time")
        for k in ("model_calls","cost_usd"):
            value=row[k]
            typ=(int,) if k=="model_calls" else (int,float)
            if value is not None and (type(value) not in typ or value<0 or not math.isfinite(value)):
                raise ValueError("invalid optional usage")
        artifact=Path(row["trace"])
        if artifact.is_absolute() or ".." in artifact.parts or not row.get("product_version"):
            raise ValueError("missing or unsafe raw trace reference")
        full=ledger_path.parent/artifact
        if full.is_symlink() or not full.is_file() or digest(full)!=row["trace_sha256"]:
            raise ValueError("raw trace integrity mismatch")
        paired[task,rep][system]=row
    clusters={}
    for task in tasks:
        points=[]
        for rep in range(1,plan["repetitions"]+1):
            pair=paired.get((task,rep),{})
            if set(pair)!=set(SYSTEMS):
                raise ValueError(f"missing paired observation for {task} repetition {rep}")
            odi,sky=(pair[s] for s in SYSTEMS)
            od_ms=odi["wall_ms"] if odi["verified"] else tasks[task]["timeout_ms"]
            sky_ms=sky["wall_ms"] if sky["verified"] else tasks[task]["timeout_ms"]
            points.append((100*(odi["verified"]-sky["verified"]),od_ms/sky_ms))
        clusters[task]=points
    def metrics(sample):
        flat=[point for name in sample for point in clusters[name]]
        return statistics.fmean(row[0] for row in flat),statistics.median(row[1] for row in flat)
    names=list(tasks)
    delta,ratio=metrics(names)
    rng=random.Random(421810)
    samples=[metrics(rng.choices(names,k=len(names))) for _ in range(10000)]
    products={}
    for system in SYSTEMS:
        rows=[pair[system] for pair in paired.values()]
        data={"verified_successes":sum(row["verified"] for row in rows),"trials":len(rows),
              "raw_wall_ms_p95":sorted(row["wall_ms"] for row in rows)[math.ceil(.95*len(rows))-1]}
        for key in ("model_calls","cost_usd"):
            known=[row[key] for row in rows if row[key] is not None]
            data[key+"_known_trials"]=len(known)
            data[key+"_known_total"]=sum(known) if known else None
        products[system]=data
    return {"qualification":False,"products":products,"matched_tasks":len(names),"repetitions_per_system":plan["repetitions"],
        "observed_trials":len(paired)*len(SYSTEMS),"success_delta_pp":delta,"paired_median_latency_ratio":ratio,
        "success_delta_lower_95ci_pp":sorted(item[0] for item in samples)[250],
        "latency_ratio_upper_95ci":sorted(item[1] for item in samples)[9749]}


def main():
    parser=argparse.ArgumentParser()
    parser.add_argument("--ledger",type=Path)
    parser.add_argument("--plan",type=Path)
    parser.add_argument("--out",type=Path,required=True)
    args=parser.parse_args()
    if bool(args.plan)!=bool(args.ledger):
        parser.error("both --plan and --ledger are required for analysis")
    result=analyze(args.plan,args.ledger) if args.plan else catalog()
    with args.out.open("x",encoding="utf-8",newline="\n") as file:
        json.dump(result,file,indent=2)
        file.write("\n")


if __name__=="__main__":
    main()
