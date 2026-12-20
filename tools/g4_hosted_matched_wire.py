"""Generate a private Kaggle task using the same encoded wire inputs."""
import argparse
from pathlib import Path

RUNTIME = '''
import time
import tempfile
import kaggle_benchmarks as kbench
from kaggle_benchmarks.content_types import images

@kbench.task(name="opendive-g4-matched-wire")
def evaluate(llm) -> float:
    roots=[p for p in Path("/kaggle/input").rglob("manifest.json")
           if json.loads(p.read_text()).get("source")=="likaixin/ScreenSpot-Pro"]
    if len(roots)!=1:
        raise RuntimeError("Expected the existing private Windows pilot")
    manifest=json.loads(roots[0].read_text())
    total=0
    hits=0
    for index,case in enumerate(choose(manifest)):
        arms=("native","resized") if index%2==0 else ("resized","native")
        for arm in arms:
            observed=frame(roots[0].parent,case,arm)
            try:
                wire,quality=jpeg(observed)
            except ValueError:
                print("WIRE_CASE",json.dumps({"case":case["id"],"arm":arm,"correct":False,
                      "error":"transport_budget","dimensions":list(observed.size)}),flush=True)
                total+=1
                continue
            started=time.perf_counter()
            error=None
            raw=None
            text=None
            try:
                instruction=(NORM+" Report not_found, ambiguous, or uncertain with -1 for x and y if there is no unique visible target. "
                             f"Locate: {case['instruction']} Return a JSON object with only keys status, x, y.")
                with tempfile.TemporaryDirectory() as folder:
                    path=Path(folder)/"observation.jpg"
                    path.write_bytes(wire)
                    with kbench.chats.new(case["id"]+"-"+arm):
                        text=str(llm.prompt(instruction,image=images.from_path(str(path))))
                raw=json.loads(text)
            except Exception as exc:
                error=type(exc).__name__
            row=result(case,arm,"normalized",observed,wire,quality,raw,
                       round((time.perf_counter()-started)*1000,3))
            row["raw_text"]=text
            row["error"]=error
            hits+=int(row["correct"])
            total+=1
            print("WIRE_CASE",json.dumps(row),flush=True)
    print("WIRE_RESULT",json.dumps({"checked":total,"correct":hits}),flush=True)
    return hits/total

# %%
evaluate.run(kbench.llm)
'''

def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output",type=Path)
    parser.add_argument("--explicit-schema",action="store_true")
    args=parser.parse_args()
    shared=Path(__file__).with_name("g4_matched_transport.py").read_text(encoding="utf-8")
    body=shared[:shared.index("\ndef local(")]
    codec=Path(__file__).with_name("visual_transport_encoding.py").read_text(encoding="utf-8")
    body=body.replace("from visual_transport_encoding import rgb_sub_rows",codec)
    with args.output.open("x",encoding="utf-8",newline="\n") as stream:
        runtime=RUNTIME
        if args.explicit_schema:
            runtime=runtime.replace("opendive-g4-matched-wire","opendive-g4-matched-wire-strict")
            runtime=runtime.replace("Return a JSON object with only keys status, x, y.",
                "Return raw JSON only with keys status, x, y, without Markdown. "
                "The only valid status for a uniquely located target is the literal 'target'. "
                "The other valid statuses are 'not_found', 'ambiguous', and 'uncertain'.")
        stream.write(body+"\n"+runtime)


if __name__=="__main__":
    main()
