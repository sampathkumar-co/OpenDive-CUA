"""Retrieve structured predictions from existing private Kaggle benchmark runs."""
import argparse
import json
import os
from pathlib import Path
import subprocess


TASKS={
    "pilot":("opendive-screenspot-pro-windows-pilot","SCREENSPOT_CASE"),
    "archive":("opendive-g4-matched-archive","ARCHIVE_CASE"),
}


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("stage",choices=TASKS)
    parser.add_argument("output",type=Path)
    parser.add_argument("models",nargs="+")
    args=parser.parse_args()
    task,tag=TASKS[args.stage]
    env={**os.environ,"PYTHONIOENCODING":"utf-8"}
    for model in args.models:
        command=["kaggle","benchmarks","tasks","log",task,"-m",model]
        try:
            process=subprocess.run(command,encoding="utf-8",errors="replace",capture_output=True,timeout=40,env=env)
            output,returncode=process.stdout,process.returncode
        except subprocess.TimeoutExpired as error:
            output=error.stdout.decode("utf-8",errors="replace") if isinstance(error.stdout,bytes) else error.stdout or ""
            returncode="timeout"
        rows=[]
        for line in output.splitlines():
            if tag+" " in line:
                try:
                    rows.append(json.JSONDecoder().raw_decode(line.split(tag+" ",1)[1].strip())[0])
                except ValueError:
                    continue
        if rows:
            filename=args.output/f"kaggle-{args.stage}-{model}.jsonl"
            with filename.open("w",encoding="utf-8",newline="\n") as stream:
                for row in rows:
                    stream.write(json.dumps(row)+"\n")
        print(args.stage,model,returncode,len(rows),sum(row["correct"] for row in rows),flush=True)


if __name__=="__main__":
    main()
