"""Compare actual Live grounding to standalone Flash on fresh synthetic interfaces."""
import argparse
import base64
import io
import json
import os
from pathlib import Path
import time
from urllib.error import HTTPError, URLError
from urllib.request import Request, build_opener, ProxyHandler

from voice_live import Config, GeminiLive, VoiceError, decode_audio, usage_fields
from voice_text import NoRedirect


WIDTH, HEIGHT = 840, 510
BOXES = [(72, 135, 302, 214), (356, 128, 604, 218),
         (146, 291, 321, 386), (483, 300, 715, 395)]
CASES = (
    ("f10", "Mariner | Signal Desk", ("Trace", "Sweep", "Pin channel", "Mark peak"), "Pin channel", 2),
    ("f11", "Aster | Calibration", ("dial", "lock", "probe", "layers"), "closed padlock icon", 1),
    ("f12", "Mercury | File Queue", ("In tray", "Inspect", "Send out", "Dismiss"), "Print receipt", None),
    ("f13", "Juniper | Deck Manager", ("Archive", "Clean", "Archive", "Update"), "Archive", None),
    ("f14", "Aster | Reconfigured", ("probe", "layers", "dial", "lock"), "closed padlock icon", 3),
)
SCHEMA = {"type": "OBJECT", "required": ["frame", "status", "box"], "properties": {
    "frame": {"type": "STRING"},
    "status": {"type": "STRING", "enum": ["found", "absent", "ambiguous"]},
    "box": {"type": "ARRAY", "items": {"type": "INTEGER"}},
}}
SYSTEM = ("Ground each request only in the current supplied screenshot. Call report once with the frame "
          "ID shown at top, found/absent/ambiguous, and [x1,y1,x2,y2] in pixels for found, [] otherwise. "
          "Do not act on the interface. After the report, speak the status in one short sentence.")


class BenchmarkConfig(Config):
    def setup(self, handle=None, system=None):
        request = super().setup(handle, system)
        request["setup"]["tools"] = [{"functionDeclarations": [
            {"name": "report", "description": "Return the visual observation with no side effects", "parameters": SCHEMA}
        ]}]
        return request


def render(heading, frame, labels, annotate=False):
    from PIL import Image, ImageDraw, ImageFont
    image = Image.new("RGB", (WIDTH, HEIGHT), "#192433")
    draw = ImageDraw.Draw(image)
    fonts = Path(os.environ.get("WINDIR", "C:/Windows")) / "Fonts"
    font = ImageFont.truetype(str(fonts / "segoeui.ttf"), 24)
    small = ImageFont.truetype(str(fonts / "segoeui.ttf"), 16)
    draw.rectangle((0, 0, WIDTH, 62), fill="#29465d")
    draw.text((26, 18), heading, font=font, fill="#fff7df")
    draw.text((751, 19), frame, font=font, fill="#fff7df")
    draw.text((24, 76), "Workspace     Operations     View", font=small, fill="#b9cfdd")
    draw.line((25, 105, 815, 105), fill="#758f9d")
    for index,(label, box) in enumerate(zip(labels, BOXES, strict=True)):
        x1, y1, x2, y2 = box
        x, y = (x1+x2)//2, (y1+y2)//2
        draw.rounded_rectangle(box, radius=9, fill="#385672", outline="#acd1db", width=2)
        if label == "lock":
            draw.arc((x-12,y-24,x+12,y+8), 180, 360, fill="#fff4d5", width=4)
            draw.rounded_rectangle((x-18,y-6,x+18,y+20),4,fill="#fff4d5")
            draw.ellipse((x-3,y+3,x+3,y+9),fill="#29465d")
        elif label == "dial":
            draw.ellipse((x-19,y-19,x+19,y+19), outline="#fff4d5", width=4)
            draw.line((x,y,x+11,y-8), fill="#fff4d5", width=4)
        elif label == "probe":
            draw.polygon([(x-19,y+18),(x+19,y+18),(x,y-19)],outline="#fff4d5",width=4)
        elif label == "layers":
            for dy in (-13,0,13):
                draw.line((x-23,y+dy,x,y+dy-9,x+23,y+dy),fill="#fff4d5",width=3)
        else:
            draw.text((x,y),label,font=font,anchor="mm",fill="#fff4d5")
        if annotate:
            draw.text((x2-24,y1+5),"ABCD"[index],font=small,fill="#e5c477")
    draw.text((25, 475), "Ready     |     Isolated development fixture", font=small, fill="#abc5d8")
    encoded = io.BytesIO()
    image.save(encoded, format="PNG", optimize=True)
    return encoded.getvalue()


def score(case, proposal):
    frame, _, _, _, index = case
    expected_status = "found" if index is not None else "ambiguous" if frame == "f13" else "absent"
    status = proposal.get("status") if isinstance(proposal,dict) else None
    box = proposal.get("box") if isinstance(proposal,dict) else None
    ok_frame = isinstance(proposal,dict) and proposal.get("frame") == frame
    result = {"expected": expected_status, "frame_match": ok_frame, "correct": False,
              "center_hit": False, "iou": None, "target_box": BOXES[index] if index is not None else None}
    if index is None:
        result["correct"] = ok_frame and status == expected_status and box == []
        return result
    if status != "found" or not isinstance(box,list) or len(box)!=4 or any(type(x) is not int for x in box):
        return result
    x1,y1,x2,y2 = box
    if not (0 <= x1 < x2 <= WIDTH and 0 <= y1 < y2 <= HEIGHT):
        return result
    a,b,c,d = BOXES[index]
    intersection=max(0,min(x2,c)-max(x1,a))*max(0,min(y2,d)-max(y1,b))
    overlap=intersection/((x2-x1)*(y2-y1)+(c-a)*(d-b)-intersection)
    result.update(iou=round(overlap,4), correct=ok_frame and overlap>=.5,
                  center_hit=ok_frame and a<=(x1+x2)/2<c and b<=(y1+y2)/2<d)
    return result


def live(client, case, image, use_candidates, audio_path=None, *, manual=False,
         mime="image/png", lead=0, describe=False):
    from benchmark_voice_live import load_pcm
    start = time.perf_counter()
    question = f"Find {case[3]} in this {WIDTH} x {HEIGHT} screenshot."
    if use_candidates:
        question += " Candidate boxes: " + str(BOXES)
    if lead:
        client.image(base64.b64encode(image).decode(), mime)
        time.sleep(lead)
    if audio_path:
        pcm=load_pcm(audio_path)
        client.begin()
        if not lead:
            client.image(base64.b64encode(image).decode(), mime)
        for offset in range(0,len(pcm),1280):
            client.audio(pcm[offset:offset+1280])
            time.sleep(.04)
        client.end()
    else:
        if manual:
            client.begin()
        if not lead:
            client.image(base64.b64encode(image).decode(), mime)
        if manual:
            # Gemini handles audio, video and text independently. Give the image
            # a bounded lead and close a single explicit activity.
            time.sleep(.25)
            client.send({"realtimeInput":{"text":question}})
            client.end()
        else:
            client.text(question)
    last_input = time.perf_counter()
    deadline=last_input+15
    result={"first_audio_ms":None,"first_proposal_ms":None,"proposal":None,"usage":[],
            "last_input_ms":round((last_input-start)*1000,3),"output_transcript":"","outcome":"timeout"}
    while time.perf_counter()<deadline:
        reply=client.read(.1) or {}
        if usage := usage_fields(reply.get("usageMetadata")):
            result["usage"].append(usage)
        for call in reply.get("toolCall",{}).get("functionCalls",[]):
            if call.get("name")=="report" and isinstance(call.get("id"),str):
                if result["first_proposal_ms"] is None:
                    result["proposal"]=call.get("args")
                    result["first_proposal_ms"]=round((time.perf_counter()-last_input)*1000,3)
                client.send({"toolResponse":{"functionResponses":[
                    {"id":call["id"],"name":"report","response":{"recorded":True,"acted":False}}]}})
        content=reply.get("serverContent",{})
        for part in content.get("modelTurn",{}).get("parts",[]):
            if decode_audio(part) and result["first_audio_ms"] is None:
                result["first_audio_ms"]=round((time.perf_counter()-last_input)*1000,3)
        result["output_transcript"]+=content.get("outputTranscription",{}).get("text","")
        if content.get("turnComplete"):
            result["outcome"]="complete"
            break
    result["elapsed_ms"]=round((time.perf_counter()-start)*1000,3)
    if describe:
        description=result["output_transcript"].casefold()
        result["recognized_unique_label"]="pin channel" in description
        result["recognized_screen_title"]="mariner" in description
    return result


def flash(key, case, image, select_candidate=False):
    endpoint="https://generativelanguage.googleapis.com/v1beta/models/gemini-3.8-flash:generateContent"
    payload={"systemInstruction":{"parts":[{"text":SYSTEM.replace("Call report once","Return a JSON object once")}]},
             "contents":[{"parts":[{"inlineData":{"mimeType":"image/png","data":base64.b64encode(image).decode()}},
                                  {"text":f"Find {case[3]} in this {WIDTH} x {HEIGHT} screenshot."}]}],
             "generationConfig":{"responseMimeType":"application/json","responseSchema":SCHEMA,
                                 "thinkingConfig":{"thinkingLevel":"LOW"},"maxOutputTokens":1024}}
    if select_candidate:
        payload["systemInstruction"]["parts"][0]["text"] = (
            "Ground the target in the latest image. Read the frame ID. Select A/B/C/D only if unique. "
            "Return absent if missing, ambiguous if several match, and NONE when abstaining.")
        payload["generationConfig"]["responseSchema"] = {"type":"OBJECT","required":["frame","status","candidate"],
            "properties":{"frame":{"type":"STRING"},"status":{"type":"STRING","enum":["found","absent","ambiguous"]},
                          "candidate":{"type":"STRING","enum":["A","B","C","D","NONE"]}}}
    request=Request(endpoint,json.dumps(payload).encode(),headers={"Content-Type":"application/json","x-goog-api-key":key})
    start=time.perf_counter()
    result={"proposal":None,"outcome":"timeout","usage":[],"first_audio_ms":None,"first_proposal_ms":None}
    try:
        with build_opener(ProxyHandler({}),NoRedirect()).open(request,timeout=18) as raw:
            response=json.loads(raw.read(262144))
        result["usage"]=[response.get("usageMetadata",{})]
        result["raw_text"]=response["candidates"][0]["content"]["parts"][-1]["text"]
        result["proposal"]=json.loads(result["raw_text"])
        if select_candidate:
            proposal=result["proposal"]
            candidate=proposal.get("candidate")
            if candidate in ("A","B","C","D"):
                proposal["box"]=list(BOXES["ABCD".index(candidate)])
            elif candidate=="NONE":
                proposal["box"]=[]
        result["first_proposal_ms"]=round((time.perf_counter()-start)*1000,3)
        result["outcome"]="complete"
    except HTTPError as err:
        result["outcome"]=f"HTTP {err.code}"
        try:
            error=json.loads(err.read(8192)).get("error",{})
            result["provider_status"]=error.get("status")
            result["provider_detail"]=str(error.get("message","")).replace(key,"[redacted]")[:400]
        except (ValueError, OSError):
            pass
    except (OSError, URLError, ValueError, KeyError, IndexError) as err:
        result["outcome"]=type(err).__name__
    result["elapsed_ms"]=round((time.perf_counter()-start)*1000,3)
    return result


def main():
    parser=argparse.ArgumentParser()
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--variant", choices=("cold","persistent","candidates","flash","flash-candidates","audio"), required=True)
    parser.add_argument("--audio",type=Path)
    parser.add_argument("--manual",action="store_true")
    parser.add_argument("--lead",type=float,choices=(0,1.25,2.0),default=0)
    parser.add_argument("--model",choices=("gemini-4-live","gemini-live-1","gemini-3.8-live"),default="gemini-4-live")
    parser.add_argument("--describe",action="store_true")
    parser.add_argument("--jpeg",action="store_true")
    parser.add_argument("--confirmed-free-project", action="store_true", required=True)
    args=parser.parse_args()
    if args.variant=="audio" and args.audio is None:
        parser.error("audio variant needs a generated WAV")
    args.output.mkdir()
    key=os.environ["GEMINI_API_KEY"]
    client=None
    standalone=args.variant in ("flash","flash-candidates")
    with (args.output/"raw.jsonl").open("x",encoding="utf-8",newline="\n") as evidence:
        for case in (CASES[:1] if args.variant=="audio" else CASES):
            image=render(case[1],case[0],case[2],annotate=args.variant=="flash-candidates")
            (args.output/(case[0]+".png")).write_bytes(image)
            mime="image/png"
            if args.jpeg:
                from PIL import Image
                encoded=io.BytesIO()
                with Image.open(io.BytesIO(image)) as picture:
                    picture.save(encoded,format="JPEG",quality=92)
                image=encoded.getvalue()
                mime="image/jpeg"
                (args.output/(case[0]+".jpg")).write_bytes(image)
            setup=None
            try:
                if standalone:
                    result=flash(key,case,image,args.variant=="flash-candidates")
                else:
                    if client is None:
                        config=Config if args.describe else BenchmarkConfig
                        system=("Identify the requested interface only from the latest image. "
                                "Say if it is unavailable." if args.describe else SYSTEM)
                        client=GeminiLive(config(args.model,compress_context=True), key,system=system)
                        start=time.perf_counter()
                        client.connect()
                        setup=round((time.perf_counter()-start)*1000,3)
                    result=live(client,case,image,args.variant=="candidates",args.audio,manual=args.manual,mime=mime,lead=args.lead,describe=args.describe)
            except Exception as err:
                result={"outcome":str(err) if isinstance(err,VoiceError) else type(err).__name__,"proposal":None}
            result.update(case=case[0],variant=args.variant,model="gemini-3.8-flash" if standalone else args.model,lead=args.lead,manual=args.manual,mime=mime,target=case[3],setup_ms=setup,image_bytes=len(image),
                          transmissions=int(standalone or result.get("last_input_ms") is not None))
            result.update(score(case,result.get("proposal")))
            evidence.write(json.dumps(result,ensure_ascii=True)+"\n")
            evidence.flush()
            print(case[0],result["outcome"],result.get("first_proposal_ms"),result["correct"],flush=True)
            if client and (args.variant=="cold" or result["outcome"]!="complete"):
                client.close()
                client=None
            if result["outcome"]=="HTTP 429":
                break
    if client:
        client.close()


if __name__=="__main__":
    main()
