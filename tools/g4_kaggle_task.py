"""Run in Kaggle Community Benchmarks, not a production inference service.
Upload g4_benchmark.py and a sealed dataset as inputs. No external API key.
Choose a model using Kaggle's current model selector; do not guess model IDs.
"""
import time
import pathlib
import kaggle_benchmarks as kbench
from kaggle_benchmarks.content_types import images
from g4_benchmark import PROMPT,load_sealed,score,summarize

@kbench.task(name="opendive_visual_grounding_v1")
def evaluate(llm, dataset_root: str, manifest_seal: str) -> float:
    manifest=load_sealed(dataset_root,manifest_seal)
    rows=[]
    for case in manifest["cases"]:
        # Isolated history for each image. No expected boxes, labels, filenames
        # or other oracle metadata sent to the model.
        image=images.from_path(str(pathlib.Path(dataset_root)/(case["id"]+".png")))
        start=time.perf_counter()
        response=None
        try:
            with kbench.chats.new(case["id"]):
                response=llm.prompt(PROMPT+"\nRequested target: "+case["query"],image=image)
        except Exception as exc:
            print("MODEL_ERROR",case["id"],type(exc).__name__)
        elapsed=(time.perf_counter()-start)*1000
        rows.append({"id":case["id"],"response":response if isinstance(response,str) else None,"elapsed_ms":elapsed})
        r=score(case,rows[-1]["response"])
        print("G4_CASE",case["id"],r["reason"],"critical_miss",r["critical_miss"],"elapsed_ms",round(elapsed,2))
    result=summarize(manifest,rows)
    import json
    print("G4_BENCHMARK_RESULT",json.dumps(result,allow_nan=False))
    # This is a model-only score. No native execution or G4 qualification.
    return result["accuracy"]
# Explicitly run from the notebook after confirming quota and selecting model:
# evaluate.run(llm=kbench.llm,dataset_root="/kaggle/input/.../...",manifest_seal="...")
