"""Run the declared practical cohort against one optimized Windows build."""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import sys


def write(path, data):
    path.write_text(json.dumps(data, indent=2)+"\n", encoding="utf-8")


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("fixture", type=Path)
    parser.add_argument("manifest", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--browser-python", type=Path, required=True)
    args=parser.parse_args()
    code=Path(__file__).resolve().parent
    args.output.mkdir(exist_ok=False)
    manifest=json.loads(args.manifest.read_text(encoding="utf-8"))
    entries=manifest["cases"]
    assert len(entries)==40 and len({entry["id"] for entry in entries})==40
    rows=[]
    for entry in entries:
        name,cap=entry["id"],entry["capability"]
        base=args.output/name
        raw, case=base.with_suffix(".json"),args.output/(name+"-case.json")
        if cap in {"unfamiliar_native","opaque_visual"}:
            reason=("No disposable installed-app route and independent witness prepared for this case" if cap=="unfamiliar_native"
                    else "No authorized live specialist and independently witnessed opaque-control fixture")
            rows.append({"id":name,"capability":cap,"status":"blocked","reason":reason})
            continue
        binary=str(args.binary.resolve(strict=True))
        if cap=="document":
            old,new=entry["old"],entry["new"]
            instruction=f'Replace "{old}" with "{new}" in the current document. Save a new copy of the result as completed.txt in the workspace.'
            write(case,[{"id":name,"text":entry["text"],"old":old,"new":new,"intent":instruction,"filename":"completed.txt"}])
            cmd=[sys.executable,"-B",str(code/"milestone_workbench_document.py"),binary,str(raw),
                 "--edit","--save-copy","--case-file",str(case),"--case",name]
        else:
            output="Export the supporting text to a new workspace file named registration-notes.txt."
            if cap=="web":
                request={"urls":[],"discover":True,"required":entry["expected"],
                         "instruction":entry["query"]+" Cite the evidence. "+output}
            else:
                transfer=cap in {"handoff","learn"}
                destination="Transfer the exact quotation and source URL into Receiving note." if transfer else output
                request={"urls":[f'https://www.rfc-editor.org/rfc/rfc{entry["rfc"]}.html'],
                    "instruction":"Find the following quotation. "+entry["ask"]+" "+destination+
                                  " Quote only the source without a summary.",
                    "expected":entry["expected"],"minimum_occurrences":1}
            write(case,request)
            cmd=[str(args.browser_python),"-B",str(code/"milestone_workbench_public.py"),binary,str(raw),"--case",str(case)]
            if cap in {"handoff","learn"}:
                cmd+=["--transfer",str(args.fixture.resolve(strict=True))]
            if cap=="learn":
                cmd.append("--learn")
            if cap=="resume":
                cmd.append("--checkpoint")
        with base.with_suffix(".log").open("wb") as logs:
            try:
                result=subprocess.run(cmd,stdout=logs,stderr=subprocess.STDOUT,timeout=100)
                status="witness_pass" if result.returncode==0 else "failed"
            except subprocess.TimeoutExpired:
                status="timed_out"
        row={"id":name,"capability":cap,"status":status,"raw":raw.name if raw.is_file() else None}
        rows.append(row)
        print(name,cap,status,flush=True)
        write(args.output/"results.json",{"manifest_sha256":hashlib.sha256(args.manifest.read_bytes()).hexdigest(),"rows":rows})
        if raw.is_file() and any(token in raw.read_text(encoding="utf-8") for token in
                                   ("returned HTTP 429","returned HTTP 401","returned HTTP 403")):
            break
    seen={row["id"] for row in rows}
    rows.extend({"id":entry["id"],"capability":entry["capability"],"status":"not_run_due_to_provider"}
                for entry in entries if entry["id"] not in seen)
    write(args.output/"results.json",{"manifest_sha256":hashlib.sha256(args.manifest.read_bytes()).hexdigest(),"rows":rows})


if __name__=="__main__":
    main()
