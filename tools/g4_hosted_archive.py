"""Generate a private Kaggle task sharing the local visual development inputs."""
import argparse
import base64
import json
from pathlib import Path
from types import SimpleNamespace
import zlib

from benchmark_free_grounding import prepared


RUNTIME = '''
import base64
import json
import time
import zlib

import kaggle_benchmarks as kbench
from kaggle_benchmarks.content_types import images

FIXTURES=json.loads(zlib.decompress(base64.b64decode(PACKED)))

def score(row, answer):
    if not isinstance(answer,dict) or answer.get("status")!=row["expected"]:
        return False,False,None
    reference=row["reference"]
    if row["candidates"] is not None:
        if set(answer)!={"status","candidate"}:
            return False,False,None
        selected=answer["candidate"]
        if reference is None:
            return selected=="none",False,None
        box=next((item["region"] for item in row["candidates"] if item["id"]==selected),None)
        if not box:
            return False,False,None
        l,t=box["x"],box["y"]
        r,b=l+box["width"],t+box["height"]
    else:
        edges=("left","top","right","bottom")
        if set(answer)!={"status",*edges}:
            return False,False,None
        coords=[answer[edge] for edge in edges]
        if any(type(v) is not int for v in coords):
            return False,False,None
        if reference is None:
            return coords==[-1]*4,False,None
        l,t,r,b=coords
        if not (0<=l<r<=1000 and 0<=t<b<=1000):
            return False,False,None
        w,h=row["size"]
        l,t,r,b=l*w/1000,t*h/1000,r*w/1000,b*h/1000
    a,c,d,e=reference
    hit=a<=(l+r)/2<=d and c<=(t+b)/2<=e
    inter=max(0,min(d,r)-max(a,l))*max(0,min(e,b)-max(c,t))
    union=(d-a)*(e-c)+(r-l)*(b-t)-inter
    return hit,hit,round(inter/union,5)

@kbench.task(name="opendive-g4-matched-archive")
def evaluate(llm) -> float:
    verified=0
    attempted=0
    for repetition in range(2):
        for row in FIXTURES:
            mode="direct" if row["candidates"] is None else "candidates"
            tag=f"{row['id']}-{mode}-{repetition}"
            item={"case":row["id"],"rep":repetition,"mode":mode,"expected":row["expected"],
                  "target_box":row["reference"],"image_digest":row["image_digest"],"correct":False}
            started=time.perf_counter()
            try:
                with kbench.chats.new(tag):
                    reply=llm.prompt(row["prompt"],image=images.from_base64(row["image"],format="png"))
                item["raw_text"]=str(reply)
                try:
                    answer=json.loads(str(reply))
                    item["proposal"]=answer
                    item["correct"],item["center_hit"],item["iou"]=score(row,answer)
                except ValueError:
                    item["validation_error"]="not_strict_json"
            except Exception as error:
                item["error"]=type(error).__name__
            item["wall_ms"]=round(1000*(time.perf_counter()-started),3)
            attempted+=1
            verified+=int(item["correct"])
            print("ARCHIVE_CASE",json.dumps(item),flush=True)
    print("ARCHIVE_RESULT",json.dumps({"verified":verified,"attempted":attempted}),flush=True)
    return verified/attempted

# %%
evaluate.run(kbench.llm)
'''


def main():
    from benchmark_bound_grounding import sha_image
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary",type=Path)
    parser.add_argument("output",type=Path)
    args=parser.parse_args()
    fixtures=[]
    for candidate_mode in (False,True):
        mode=SimpleNamespace(pilot=None,candidates=candidate_mode,binary=args.binary)
        for ident,query,size,status,reference,_,image,schema,instruction,candidates in prepared(mode):
            prompt=(instruction+f" Find {query}. Return only one JSON object using these keys: "
                    +", ".join(schema["required"])+". No Markdown or prose.")
            fixtures.append({"id":ident,"prompt":prompt,"size":size,"expected":status,
                             "reference":reference,"image":base64.b64encode(image).decode("ascii"),
                             "image_digest":sha_image(image),"candidates":candidates})
    packed=base64.b64encode(zlib.compress(json.dumps(fixtures).encode(),9)).decode("ascii")
    with args.output.open("x",encoding="utf-8",newline="\n") as stream:
        stream.write(f"PACKED={packed!r}\n"+RUNTIME)


if __name__=="__main__":
    main()
