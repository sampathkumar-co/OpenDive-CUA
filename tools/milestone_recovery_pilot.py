"""Run the frozen positive pilot with the production Windows Workbench."""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import sys


def write(path,value):
    path.write_text(json.dumps(value,indent=2)+"\n",encoding="utf-8")


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary",type=Path)
    parser.add_argument("fixture",type=Path)
    parser.add_argument("manifest",type=Path)
    parser.add_argument("output",type=Path)
    parser.add_argument("--browser-python",type=Path,required=True)
    parser.add_argument("--model",default="gemini-3.5-flash-lite")
    args=parser.parse_args()
    code=Path(__file__).resolve().parent
    cases=args.manifest.read_bytes()
    manifest=json.loads(cases)
    assert len(manifest["positives"])==12 and manifest["positive_threshold"]==10
    args.output.mkdir(exist_ok=False)
    rows=[]
    provider_blocker=None
    for entry in manifest["positives"]:
        item=dict(case=entry["id"],route=entry["route"])
        name,route=entry["id"],entry["route"]
        raw=args.output/(name+".json")
        spec=args.output/(name+"-case.json")
        log=args.output/(name+".log")
        if route=="installed_application":
            item.update(result="blocked",reason="No prepared disposable installed-app session with the declared witness")
        elif route!="document" and provider_blocker:
            item.update(result="blocked",reason=provider_blocker)
        else:
            binary=str(args.binary.resolve(strict=True))
            if route=="document":
                write(spec,[entry])
                command=[sys.executable,"-B",str(code/"milestone_workbench_document.py"),binary,str(raw),
                    "--edit","--save-copy","--allow-existing-editor","--local-only","--case-file",str(spec),"--case",name]
            else:
                write(spec,{key:value for key,value in entry.items() if key not in {"route","id"}})
                command=[str(args.browser_python),"-B",str(code/"milestone_workbench_public.py"),binary,str(raw),
                    "--case",str(spec),"--model",args.model,"--recovery-calls","2","--phase-timeout","90"]
                if route in {"transfer","learn"}:
                    command+=["--transfer",str(args.fixture.resolve(strict=True))]
                if route=="learn":
                    command.append("--learn")
                if route=="checkpoint":
                    command.append("--checkpoint")
            with log.open("wb") as stream:
                try:
                    result=subprocess.run(command,stdout=stream,stderr=subprocess.STDOUT,timeout=315)
                    item["result"]="witness_pass" if result.returncode==0 else "failed"
                except subprocess.TimeoutExpired:
                    item["result"]="timed_out"
            if raw.is_file():
                item["trace"]=raw.name
                content=raw.read_text(encoding="utf-8")
                for status in (401,403,429):
                    if f"planning endpoint returned HTTP {status}" in content:
                        provider_blocker=f"Planning provider HTTP {status}; no further remote requests sent"
                data=json.loads(content)
                item.update(elapsed_ms=round(data["elapsed_ms"],3),model_attempts=data["model_calls"],
                            reported_tokens=data["tokens"])
        print(json.dumps(item),flush=True)
        rows.append(item)
        write(args.output/"results.json",{"manifest_sha256":hashlib.sha256(cases).hexdigest(),"rows":rows})


if __name__=="__main__":
    main()
