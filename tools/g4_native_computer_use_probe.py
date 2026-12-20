"""Probe official desktop Computer Use on owned synthetic screens, without executing tools."""
import argparse
import base64
import hashlib
import json
import os
from pathlib import Path
import time
from urllib.error import HTTPError
from urllib.request import ProxyHandler, Request, build_opener

from benchmark_live_candidate_replay import archive_cases
from g4_matched_transport import jpeg, point
from voice_text import NoRedirect


MODELS=("gemini-3.8-flash","gemini-3.5-flash-lite")
HOST="https://generativelanguage.googleapis.com"


def request(opener,url,key,body=None):
    headers={"x-goog-api-key":key,"Content-Type":"application/json"}
    transfer=Request(url,data=None if body is None else json.dumps(body).encode(),headers=headers)
    try:
        with opener.open(transfer,timeout=22) as response:
            return {"http":response.status,"body":json.loads(response.read(262144))}
    except HTTPError as error:
        try:
            body=json.loads(error.read(8192))
            return {"http":error.code,"error":str(body.get("error",{}).get("message","")).replace(key,"[redacted]")[:600]}
        except ValueError:
            return {"http":error.code}
    except (OSError,ValueError) as error:
        return {"error":type(error).__name__}


def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("output",type=Path)
    p.add_argument("--confirmed-free-project",action="store_true",required=True)
    args=p.parse_args()
    key=os.environ["GEMINI_API_KEY"]
    opener=build_opener(ProxyHandler({}),NoRedirect())
    with args.output.open("x",encoding="utf-8",newline="\n") as out:
        for model in MODELS:
            info=request(opener,f"{HOST}/v1beta/models/{model}",key)
            for ident,query,image,expected,reference,_ in archive_cases():
                if ident not in ("f10","f12","f13"):
                    continue
                wire,_=jpeg(image)
                input_=[{"type":"text","text":f"This is a disposable test fixture. Identify the visible {query} control. "
                        "Only propose one click when the target is uniquely visible. If absent or ambiguous, explain without a tool call."},
                        {"type":"image","data":base64.b64encode(wire).decode("ascii"),"mime_type":"image/jpeg"}]
                payload={"model":model,"input":input_,"tools":[{"type":"computer_use","environment":"desktop",
                                                                  "enable_prompt_injection_detection":True}]}
                started=time.perf_counter()
                result=request(opener,f"{HOST}/v1/interactions",key,payload) if info.get("http")==200 else {"error":"unverified_model_access"}
                steps=result.get("body",{}).get("steps",[])
                calls=[step for step in steps if step.get("type")=="function_call"]
                predicted=None
                if len(calls)==1 and calls[0].get("name")=="click":
                    coords=calls[0].get("arguments",{})
                    if isinstance(coords,dict):
                        predicted=point({"status":"target","x":coords.get("x"),"y":coords.get("y")},image.size,"normalized")
                score=bool(reference and predicted and reference[0]<=predicted[0]<reference[2] and reference[1]<=predicted[1]<reference[3])
                row={"model":model,"case":ident,"expected":expected,"model_info_http":info.get("http"),
                     "wire_sha256":hashlib.sha256(wire).hexdigest(),"raw":result,"calls":len(calls),
                     "center_hit":score,"abstention_observed":bool(not calls and result.get("http")==200 and expected!="target"),
                     "wall_ms":round((time.perf_counter()-started)*1000,3),"executed":False}
                out.write(json.dumps(row)+"\n")
                out.flush()
                print(model,ident,result.get("http"),len(calls),score,flush=True)
                if result.get("http") in (400,403,404,429):
                    break


if __name__=="__main__":
    main()
