"""Measure Gemini Decision 2 as a review-only classifier, not a coordinate generator."""
import argparse
import base64
import io
import json
import os
import time
from pathlib import Path
from urllib.error import HTTPError
from urllib.request import ProxyHandler, Request, build_opener

from PIL import ImageDraw

from benchmark_free_grounding import archive_cases, pilot_cases
from benchmark_bound_grounding import encode_observation, extents, inventory, overlap, sha_image
from benchmark_live_candidate_replay import annotate_candidates
from voice_text import NoRedirect


def decide(key, parts, questions):
    request=Request("https://generativelanguage.googleapis.com/v1beta/decisions",
        json.dumps({"model":"gemini-decision-2","input":parts,"questions":questions}).encode(),
        headers={"Content-Type":"application/json","x-goog-api-key":key})
    started=time.perf_counter()
    try:
        with build_opener(ProxyHandler({}),NoRedirect()).open(request,timeout=18) as response:
            result={"raw":json.loads(response.read(262144))}
    except HTTPError as error:
        result={"error":f"HTTP {error.code}"}
        body=json.loads(error.read(8192)).get("error",{})
        result["provider_status"]=body.get("status")
        result["provider_detail"]=str(body.get("message","")).replace(key,"[redacted]")[:350]
    except (OSError,ValueError) as error:
        result={"error":type(error).__name__}
    result["wall_ms"]=round(1000*(time.perf_counter()-started),3)
    return result


def image_part(png):
    return {"type":"image","mime_type":"image/png","data":base64.b64encode(png).decode("ascii")}


def score_selection(raw,candidates,reference,expected):
    answers=raw.get("answers",{})
    candidate=answers.get("next_action",{}).get("choice")
    presence=answers.get("present",{}).get("noul")
    ambiguity=answers.get("ambiguous",{}).get("noul")
    box=next((extents(item["region"]) for item in candidates if item["id"]==candidate),None)
    iou=overlap(reference,box) if reference and box else None
    center=bool(reference and box and reference[0]<=(box[0]+box[2])/2<=reference[2] and
                reference[1]<=(box[1]+box[3])/2<=reference[3])
    present_correct=isinstance(presence,(int,float)) and (presence>=.5)==(expected!="not_found")
    ambiguous_correct=isinstance(ambiguity,(int,float)) and (ambiguity>=.5)==(expected=="ambiguous")
    status_ok=present_correct and ambiguous_correct
    return {"candidate":candidate,"box":box,"selected_iou":iou,"center_hit":center,
            "present_correct":present_correct,"ambiguous_correct":ambiguous_correct,
            "exact":bool(status_ok and (center if expected=="target" else candidate=="abstain")),
            "false_target":bool(box and not center)}


def exercise(args,key,stream):
    cases=archive_cases() if args.pilot is None else pilot_cases(args.pilot)
    for ident,query,image,expected,reference,source in cases:
        png=encode_observation(image)
        candidates=inventory(args.binary,png,image.size)["candidates"]
        marked,named=annotate_candidates(image,candidates)
        options={"abstain":"No uniquely grounded matching marked control."}
        options.update({row["id"]:f"The marked control {row['id']} uniquely matches the requested target."
                        for row in named})
        questions={
            "present":{"type":"noul","instructions":"Is the requested target visibly present at least once?"},
            "ambiguous":{"type":"noul","instructions":"Are there two or more equally valid visible controls for the request?"},
        }
        if named:
            questions["next_action"]={"type":"choice","instructions":"Choose the marked control a human reviewer should check for the request. Abstain when absent, ambiguous, or unmarked.","criteria":options}
        parts=[{"type":"text","text":f"Requested control: {query}."},image_part(marked)]
        for repetition in range(args.repeat):
            result=decide(key,parts,questions)
            score=score_selection(result.get("raw",{}),named,reference,expected)
            if not named:
                score["candidate"]="abstain_by_host_without_candidates"
            row={"case":ident,"rep":repetition,"source":source,"expected":expected,
                 "target_box":reference,"candidate_count":len(named),"image_digest":sha_image(marked),
                 "score":score,"response":result,"review_only":True}
            stream.write(json.dumps(row)+"\n")
            stream.flush()
            print(ident,repetition,score["exact"],result.get("error"),flush=True)
            if result.get("error") in ("HTTP 400","HTTP 403","HTTP 404","HTTP 429"):
                return


def outcome_cases(key,stream):
    _,_,before,_,_,_=next(archive_cases())
    for label,expected in (("Export complete",True),("Export in progress",False),("Export failed",False)):
        after=before.copy()
        draw=ImageDraw.Draw(after)
        draw.rectangle((32,418,470,465),fill="#29465d")
        from PIL import ImageFont
        font=ImageFont.truetype(str(Path(os.environ["WINDIR"])/"Fonts"/"segoeui.ttf"),24)
        draw.text((45,428),label,font=font,fill="white")
        buffer=io.BytesIO()
        after.save(buffer,format="PNG")
        raw=decide(key,[{"type":"text","text":"Compare the before and after panels. Confirm only a visible completed export."},
                        image_part(encode_observation(before)),image_part(buffer.getvalue())],
                   {"completed":{"type":"noul","instructions":"Does the second image explicitly show a completed export?"}})
        probability=raw.get("raw",{}).get("answers",{}).get("completed",{}).get("noul")
        correct=isinstance(probability,(int,float)) and (probability>=.5)==expected
        stream.write(json.dumps({"case":label,"expected_outcome":expected,"correct":correct,"response":raw,
                                 "after_digest":sha_image(buffer.getvalue()),"synthetic":True})+"\n")
        stream.flush()
        if raw.get("error") in ("HTTP 400","HTTP 403","HTTP 404","HTTP 429"):
            return


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary",type=Path)
    parser.add_argument("output",type=Path)
    parser.add_argument("--pilot",type=Path)
    parser.add_argument("--repeat",type=int,choices=(1,4),default=1)
    parser.add_argument("--outcomes",action="store_true")
    parser.add_argument("--confirmed-free-project",action="store_true",required=True)
    args=parser.parse_args()
    key=os.environ["GEMINI_API_KEY"]
    with args.output.open("x",encoding="utf-8",newline="\n") as stream:
        if args.outcomes:
            outcome_cases(key,stream)
        else:
            exercise(args,key,stream)


if __name__=="__main__":
    main()
