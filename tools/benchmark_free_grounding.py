"""Compare isolated review-only Gemini calls on unchanged development labels."""
import argparse
import base64
import hashlib
import io
import json
import math
import os
from pathlib import Path
import time
from urllib.error import HTTPError
from urllib.request import ProxyHandler, Request, build_opener
from uuid import uuid4

from PIL import Image

from benchmark_bound_grounding import candidate_result, candidate_schema, encode_observation, inventory, overlap, sha_image
from benchmark_live_candidate_replay import annotate_candidates, archive_cases
from voice_live import Config, GeminiLive, VoiceError, usage_fields
from voice_text import NoRedirect


LIVE = {"gemini-3.8-live-extended-thinking", "gemini-3.8-live", "gemini-4-live",
        "gemini-3.1-flash-live-preview", "gemini-2.5-flash-native-audio-preview-12-2025"}
STANDALONE = {"gemini-4-hydrogen", "gemini-4-helium"}
STATUS = ["target", "not_found", "ambiguous", "uncertain"]
EDGE = ["left", "top", "right", "bottom"]
DIRECT_SCHEMA = {"type": "object", "required": ["status", *EDGE], "properties": {
    "status": {"type":"string", "enum": STATUS},
    **{name: {"type":"integer", "minimum":-1, "maximum":1000} for name in EDGE},
}}
DIRECT = ("Identify a uniquely matching control from the image. Return status target and the bounding box "
          "as named integer edges on a 0..1000 axis for each dimension, with x growing right and y down. "
          "For not_found, ambiguous or uncertain, set all four edges to -1.")
CANDIDATE = ("Identify a uniquely matching control from the image. Return target with its visible marked ID. "
             "For a missing target return not_found; for duplicates return ambiguous; for a visible target "
             "without a marker or a difficult decision return uncertain. Use candidate none when abstaining.")


def projected(payload, size):
    if not isinstance(payload, dict) or set(payload) != {"status", *EDGE}:
        raise ValueError("unstructured coordinates")
    status = payload["status"]
    if status not in STATUS:
        raise ValueError("unknown status")
    values = [payload[edge] for edge in EDGE]
    if any(type(value) is not int for value in values):
        raise ValueError("noninteger coordinates")
    if status != "target" and values == [-1]*4:
        return {"status":status, "box":None}
    left,top,right,bottom = values
    if status == "target" and 0 <= left < right <= 1000 and 0 <= top < bottom <= 1000:
        w,h = size
        return {"status":status, "box":[left*w/1000,top*h/1000,right*w/1000,bottom*h/1000]}
    raise ValueError("invalid bounds or contradictory status")


class ExperimentConfig(Config):
    def __post_init__(self):
        if self.model not in LIVE:
            raise ValueError("unknown evaluation model")

    def setup(self, handle=None, system=None):
        if handle is not None:
            raise ValueError("evaluation sessions do not resume")
        setup = super().setup(None,system)["setup"]
        setup.pop("sessionResumption")
        setup["tools"] = [{"functionDeclarations":[self.declaration]}]
        if resolution := getattr(self,"media_resolution",None):
            setup["generationConfig"]["mediaResolution"]=resolution
        return {"setup":setup}


def live_call(key, model, image, query, schema, instruction, *, manual_activity=False, audio_path=None, mime="image/png", media_resolution=None):
    tool = "report_" + uuid4().hex
    extended = model == "gemini-3.8-live-extended-thinking"
    config = ExperimentConfig(model, thinking="LOW" if extended else "")
    config.media_resolution=media_resolution
    schema = {k:v for k,v in schema.items() if k!="additionalProperties"}
    config.declaration = {"name":tool, "description":"Record an observation for review only.", "parameters":schema}
    if extended:
        config.declaration["behavior"] = "NON_BLOCKING"
    api = GeminiLive(config,key,system=instruction+" Call the declared reporting function once.")
    audit = {"usage":[], "calls":[], "transport":"live", "tool_name":tool,
             "image_digest":sha_image(image), "images_sent":0, "bound":False,
             "manual_activity":manual_activity, "reported_turns":[],
             "media_resolution_requested":media_resolution}
    start = time.perf_counter()
    try:
        api.connect()
        if manual_activity or audio_path is not None:
            api.begin()
        api.image(base64.b64encode(image).decode("ascii"), mime)
        audit["images_sent"] = 1
        lead_until=time.monotonic()+1.25
        while time.monotonic()<lead_until:
            event = api.read(min(.10,max(.001,lead_until-time.monotonic()))) or {}
            if {"serverContent","toolCall","toolCallCancellation","usageMetadata","goAway"} & event.keys():
                audit["error"]="pre_query_output"
                return audit
        if audio_path is not None:
            from benchmark_voice_live import load_pcm
            pcm=load_pcm(audio_path)
            audit["synthetic_audio_sha256"]=hashlib.sha256(pcm).hexdigest()
            for offset in range(0,len(pcm),1280):
                api.audio(pcm[offset:offset+1280])
                time.sleep(.04)
            api.end()
        elif manual_activity:
            api.send({"realtimeInput":{"text":query}})
            api.end()
        else:
            api.text(query)
        sent=time.perf_counter()
        terminal=False
        while time.perf_counter()-sent<14:
            msg=api.read(.10) or {}
            if usage := usage_fields(msg.get("usageMetadata")):
                audit["usage"].append(usage)
            content=msg.get("serverContent",{})
            if "toolCallCancellation" in msg or content.get("interrupted"):
                audit["error"]="interrupted"
                return audit
            for call in msg.get("toolCall",{}).get("functionCalls",[]):
                name,ident=call.get("name"),call.get("id")
                audit["calls"].append({"name":name,"args":call.get("args"),
                                        "ms":round((time.perf_counter()-sent)*1000,3)})
                if name!=tool or not isinstance(ident,str) or not ident or terminal or len(audit["calls"])!=1:
                    audit["error"]="unexpected_tool_call"
                    return audit
                api.send({"toolResponse":{"functionResponses":[{"name":tool,"id":ident,
                          "response":{"executed":False}}]}})
            if content.get("turnComplete"):
                interaction=content.get("interactionStatus")
                audit["reported_turns"].append(interaction)
                if interaction in (None,"IDLE"):
                    terminal=True
            if terminal and audit["usage"]:
                break
        audit["terminal"]=terminal
        image_usage=any(d["modality"] in ("IMAGE","VIDEO") and d["tokenCount"]>0
                        for usage in audit["usage"] for d in usage.get("promptTokensDetails",[]))
        if terminal and image_usage and len(audit["calls"])==1:
            audit.update(bound=True, raw=audit["calls"][0]["args"], proposal_ms=audit["calls"][0]["ms"])
        else:
            audit["error"]="missing_terminal_image_usage_or_tool_call"
    except VoiceError as error:
        audit["error"]=str(error)
    except Exception as error:
        audit["error"]=type(error).__name__
        if type(code := getattr(getattr(error,"rcvd",None),"code",None)) is int:
            audit["provider_close_code"]=code
    finally:
        api.close()
        audit["wall_ms"]=round((time.perf_counter()-start)*1000,3)
    return audit


def standalone_call(key, model, image, query, schema, instruction):
    opener=build_opener(ProxyHandler({}),NoRedirect())
    payload={"systemInstruction":{"parts":[{"text":instruction}]},
             "contents":[{"parts":[{"inlineData":{"mimeType":"image/png","data":base64.b64encode(image).decode("ascii")}},
                                   {"text":query}]}],
             "generationConfig":{"responseMimeType":"application/json","responseJsonSchema":schema,
                                 "maxOutputTokens":1024,"thinkingConfig":{"thinkingLevel":"LOW"}}}
    request=Request(f"https://generativelanguage.googleapis.com/v1beta/models/{model}:generateContent",
                    json.dumps(payload).encode(),headers={"Content-Type":"application/json","x-goog-api-key":key})
    audit={"usage":[],"transport":"generateContent","image_digest":sha_image(image),"bound":False,"images_sent":1}
    start=time.perf_counter()
    try:
        with opener.open(request,timeout=24) as response:
            value=json.loads(response.read(262144))
        audit["usage"].append(usage_fields(value.get("usageMetadata")))
        [item]=value["candidates"]
        audit["finish_reason"]=item["finishReason"]
        audit["raw_text"]="".join(p["text"] for p in item["content"]["parts"] if "text" in p and not p.get("thought"))
        if item["finishReason"]=="STOP":
            audit.update(raw=json.loads(audit["raw_text"]),bound=True,
                         proposal_ms=round((time.perf_counter()-start)*1000,3))
    except HTTPError as error:
        audit["error"]=f"HTTP {error.code}"
        body=json.loads(error.read(8192)).get("error",{})
        audit["provider_status"]=body.get("status")
        audit["provider_detail"]=str(body.get("message","")).replace(key,"[redacted]")[:350]
    except (OSError, KeyError, ValueError) as error:
        audit["error"]=type(error).__name__
    finally:
        audit["wall_ms"]=round((time.perf_counter()-start)*1000,3)
    return audit


def pilot_cases(directory):
    root=directory if (directory/"manifest.json").is_file() else directory/"hosted-data"
    manifest=json.loads((root/"manifest.json").read_text(encoding="utf-8-sig"))
    for row in manifest["cases"]:
        data=(root/row["image_file"]).read_bytes()
        if hashlib.sha256(data).hexdigest()!=row["sha256"]:
            raise ValueError("pilot checksum mismatch")
        original=Image.open(io.BytesIO(data)).convert("RGB")
        w,h=original.size
        if list(original.size)!=row["img_size"]:
            raise ValueError("pilot dimensions differ")
        factor=min(1,math.sqrt(1920*1080/(w*h)))
        image=original.resize((int(w*factor),int(h*factor)),Image.Resampling.LANCZOS)
        while len(encode_observation(image))>260000:
            image=original.resize((int(image.width*.8),int(image.height*.8)),Image.Resampling.LANCZOS)
        bounds=[x*(image.height/h if i%2 else image.width/w) for i,x in enumerate(row["bbox"])]
        yield row["id"],row["instruction"],image,"target",bounds,{"source":manifest["revision"],
                                                                  "sha256":row["sha256"],"type":row["ui_type"]}


def prepared(args):
    cases=archive_cases() if args.pilot is None else pilot_cases(args.pilot)
    for identifier,query,image,status,reference,provenance in cases:
        png=encode_observation(image)
        if not args.candidates:
            yield identifier,query,image.size,status,reference,provenance,png,DIRECT_SCHEMA,DIRECT,None
            continue
        candidates=inventory(args.binary,png,image.size)["candidates"]
        marked,named=annotate_candidates(image,candidates)
        yield identifier,query,image.size,status,reference,provenance,marked,candidate_schema(named),CANDIDATE,named


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("model",choices=sorted(LIVE|STANDALONE))
    parser.add_argument("output",type=Path)
    parser.add_argument("--binary",type=Path)
    parser.add_argument("--pilot",type=Path)
    parser.add_argument("--candidates",action="store_true")
    parser.add_argument("--repeat",type=int,choices=(1,2,4),default=1)
    parser.add_argument("--manual-activity",action="store_true")
    parser.add_argument("--synthetic-audio",type=Path,help="Directory of generated mono 16kHz WAV files named by case")
    parser.add_argument("--confirmed-free-project",action="store_true",required=True)
    args=parser.parse_args()
    if args.candidates and not args.binary:
        parser.error("--candidates requires --binary")
    key=os.environ["GEMINI_API_KEY"]
    call=live_call if args.model in LIVE else standalone_call
    with args.output.open("x",encoding="utf-8",newline="\n") as stream:
        for repetition in range(args.repeat):
            for ident,query,size,expected,reference,source,png,schema,prompt,candidates in prepared(args):
                options={"manual_activity":True} if args.manual_activity and args.model in LIVE else {}
                if args.synthetic_audio is not None and args.model in LIVE:
                    options["audio_path"]=args.synthetic_audio/f"{ident}.wav"
                raw=call(key,args.model,png,f"Find {query}.",schema,prompt,**options)
                proposal=None
                if raw["bound"]:
                    try:
                        proposal=projected(raw["raw"],size) if candidates is None else candidate_result(raw["raw"],candidates)
                    except ValueError as error:
                        raw["validation_error"]=str(error)
                bbox=proposal.get("box") if proposal else None
                iou=overlap(reference,bbox) if bbox and reference else None
                center=bool(bbox and reference and reference[0]<=(bbox[0]+bbox[2])/2<=reference[2] and
                            reference[1]<=(bbox[1]+bbox[3])/2<=reference[3])
                correct=bool(proposal and proposal["status"]==expected and (center if reference else True))
                row={"case":ident,"rep":repetition,"model":args.model,"mode":"candidates" if args.candidates else "direct",
                     "source":source,"expected":expected,"target_box":reference,"proposal":proposal,
                     "center_hit":center,"iou":iou,"correct":correct,"raw":raw}
                stream.write(json.dumps(row)+"\n")
                stream.flush()
                print(ident,repetition,correct,raw.get("error"),flush=True)
                if raw.get("error") in ("HTTP 400","HTTP 403","HTTP 404","HTTP 429","Gemini Live handshake HTTP 429") or (
                    raw.get("provider_close_code") in (1008,1013)):
                    return


if __name__=="__main__":
    main()
