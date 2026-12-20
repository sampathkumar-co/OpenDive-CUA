"""Compare fresh and persistent review turns, refusing stale or uncorrelated callbacks."""
import argparse
import base64
import json
import os
from pathlib import Path
import time
from uuid import uuid4

from benchmark_free_grounding import ExperimentConfig
from benchmark_live_candidate_replay import archive_cases
from g4_matched_transport import NORM, POINT_SCHEMA, jpeg, point
from voice_live import GeminiLive, VoiceError, usage_fields


def transport(key):
    config=ExperimentConfig("gemini-4-live")
    schema={**POINT_SCHEMA,"required":[*POINT_SCHEMA["required"],"observation"],
            "properties":{**POINT_SCHEMA["properties"],"observation":{"type":"string"}}}
    config.declaration={"name":"review_observation","description":"Return observation token and one geometry proposal.",
                        "parameters":schema}
    return GeminiLive(config,key,system=NORM+" Use the literal status target for one unique match. "
                      "Use not_found, ambiguous, or uncertain with x=y=-1 otherwise. "
                      "Call review_observation once and echo the token from the current request.")


def review(api,png,query):
    token=uuid4().hex[:12]
    started=time.perf_counter()
    generation={"issued_observation":token,"usage":[],"calls":[],"bound":False}
    sent=False
    try:
        api.image(base64.b64encode(png).decode("ascii"),"image/jpeg")
        ready=time.monotonic()+1.25
        while time.monotonic()<ready:
            event=api.read(min(.1,max(.001,ready-time.monotonic()))) or {}
            if any(k in event for k in ("toolCall","toolCallCancellation","serverContent")):
                generation["error"]="unsolicited_or_previous_output"
                return generation
        api.text(f"Observation token {token}. Find {query}.")
        sent=True
        deadline=time.monotonic()+12
        terminal=False
        while time.monotonic()<deadline:
            msg=api.read(.1) or {}
            if usage:=usage_fields(msg.get("usageMetadata")):
                generation["usage"].append(usage)
            content=msg.get("serverContent",{})
            if msg.get("toolCallCancellation") or content.get("interrupted"):
                generation["error"]="interrupted"
                return generation
            for call in msg.get("toolCall",{}).get("functionCalls",[]):
                raw=call.get("args")
                generation["calls"].append(raw)
                if (call.get("name")!="review_observation" or not isinstance(call.get("id"),str)
                        or len(generation["calls"])!=1 or not isinstance(raw,dict)
                        or raw.get("observation")!=token or terminal):
                    generation["error"]="wrong_observation_or_tool"
                    return generation
                api.send({"toolResponse":{"functionResponses":[{"name":"review_observation","id":call["id"],
                          "response":{"executed":False}}]}})
            if content.get("turnComplete") and content.get("interactionStatus") in (None,"IDLE"):
                terminal=True
            if terminal and generation["usage"]:
                break
        if terminal and len(generation["calls"])==1 and any(
            detail["modality"] in ("IMAGE","VIDEO") and detail["tokenCount"]>0
            for usage in generation["usage"] for detail in usage.get("promptTokensDetails",[])
        ):
            generation["bound"]=True
        else:
            generation["error"]="incomplete_or_no_image_usage"
    except VoiceError as error:
        generation["error"]=str(error)
    except Exception as error:
        generation["error"]=type(error).__name__
        if type(code:=getattr(getattr(error,"rcvd",None),"code",None)) is int:
            generation["provider_close_code"]=code
    finally:
        generation["question_sent"]=sent
        generation["wall_ms"]=round((time.perf_counter()-started)*1000,3)
    return generation


def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("output",type=Path)
    p.add_argument("--confirmed-free-project",action="store_true",required=True)
    args=p.parse_args()
    key=os.environ["GEMINI_API_KEY"]
    with args.output.open("x",encoding="utf-8",newline="\n") as stream:
        for mode in ("fresh","persistent"):
            api=transport(key)
            abandoned=False
            try:
                for ident,query,image,expected,reference,_ in archive_cases():
                    row={"mode":mode,"case":ident,"target_box":reference,"expected":expected}
                    if abandoned:
                        row.update(correct=False,unattempted="persistent socket stopped after unbound turn")
                    else:
                        if api.socket is None:
                            api.connect()
                        inventory=review(api,jpeg(image)[0],query)
                        eligible=inventory["bound"]
                        raw=inventory["calls"][0] if eligible else {}
                        proposal={k:v for k,v in raw.items() if k!="observation"}
                        actual=point(proposal,image.size,"normalized")
                        valid=bool(eligible and (reference[0]<=actual[0]<reference[2] and reference[1]<=actual[1]<reference[3]
                                   if reference is not None and actual is not None
                                   else reference is None and proposal.get("status")==expected))
                        row.update(correct=valid,review=inventory,native_point=actual)
                        if mode=="fresh" or not eligible:
                            api.close()
                        if mode=="persistent" and not eligible:
                            abandoned=True
                    stream.write(json.dumps(row)+"\n")
                    stream.flush()
                    print(mode,ident,row["correct"],row.get("review",{}).get("error"),flush=True)
            finally:
                api.close()


if __name__=="__main__":
    main()
