"""Review-only comparison on an owned foreground window. No captured pixels are stored."""
import argparse
import base64
import ctypes as C
from ctypes import wintypes as W
import hashlib
import io
import json
import os
from pathlib import Path
import queue
import struct
import subprocess
import threading
import time
import tkinter as tk
from urllib.error import HTTPError
from urllib.request import ProxyHandler, Request, build_opener
from uuid import uuid4
import zlib

from benchmark_live_window import exercise
from voice_live import Config, GeminiLive, VoiceError, usage_fields
from voice_text import NoRedirect


def sha_image(data):
    return hashlib.sha256(base64.b64encode(data)).hexdigest()


def rendered_fixture(controls):
    """Generate the same development design when the foreground fixture is unavailable."""
    from PIL import Image,ImageDraw,ImageFont
    size=(740,400)
    image=Image.new("RGB",size,"#182b36")
    draw=ImageDraw.Draw(image)
    font=ImageFont.truetype(str(Path(os.environ["SystemRoot"])/"Fonts"/"segoeui.ttf"),29)
    draw.text((32,46),"Nimbus calibration bench",anchor="lm",fill="white",font=font)
    for name,l,t,r,b in controls:
        draw.rectangle((l,t,r-1,b-1),fill="#395f6a")
        draw.text(((l+r)//2,(t+b)//2),name,anchor="mm",fill="#fffbe7",font=font)
    return encode_observation(image), size


def encode_observation(image):
    # The local inventory consumes the capture encoder's RGB Sub rows.
    size = image.size
    rgb = image.convert('RGB').tobytes()
    stride=size[0]*3
    scanlines=bytearray()
    for start in range(0,len(rgb),stride):
        scanline=rgb[start:start+stride]
        scanlines.append(1)
        scanlines.extend(scanline[:3])
        scanlines.extend((scanline[i]-scanline[i-3])&255 for i in range(3,stride))
    def chunk(kind,content):
        return struct.pack(">I",len(content))+kind+content+struct.pack(">I",zlib.crc32(kind+content))
    png=b"\x89PNG\r\n\x1a\n"+chunk(b"IHDR",struct.pack(">IIBBBBB",*size,8,2,0,0,0))
    return png+chunk(b"IDAT",zlib.compress(scanlines))+chunk(b"IEND",b"")


def oracle_box(rect, source):
    left, top, right, bottom = rect
    return [left-source["x"], top-source["y"], right-source["x"], bottom-source["y"]]


def extents(region):
    return [region["x"], region["y"], region["x"]+region["width"], region["y"]+region["height"]]


def overlap(a, b):
    intersection=max(0,min(a[2],b[2])-max(a[0],b[0]))*max(0,min(a[3],b[3])-max(a[1],b[1]))
    union=(a[2]-a[0])*(a[3]-a[1])+(b[2]-b[0])*(b[3]-b[1])-intersection
    return round(intersection/union,5) if union>0 else 0


def scoped_session(binary, root, actions):
    env={k:v for k,v in os.environ.items() if k.upper() not in
         {"OPENDIVE_OPERATOR_PROTOCOL","OPENDIVE_OPERATOR_CANCEL_EVENT","GEMINI_API_KEY","GOOGLE_API_KEY"}}
    messages=queue.Queue()
    output=[]
    with subprocess.Popen([str(binary),"desktop-session","--execute","--trusted-desktop-session"],
                          stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.DEVNULL,
                          env=env,text=True,encoding="utf-8",creationflags=subprocess.CREATE_NO_WINDOW) as proc:
        def pump():
            for line in proc.stdout:
                messages.put(line)
            messages.put(None)
        threading.Thread(target=pump,daemon=True).start()
        def receive():
            end=time.monotonic()+12
            while time.monotonic()<end:
                root.update()
                try:
                    line=messages.get(timeout=.02)
                except queue.Empty:
                    continue
                if line is None:
                    raise RuntimeError("local desktop session exited")
                return json.loads(line)
            raise TimeoutError("local desktop response")
        assert receive()["ready"]
        try:
            for make_action in actions:
                action=make_action(output)
                start=time.perf_counter()
                proc.stdin.write(json.dumps(action)+"\n")
                proc.stdin.flush()
                review=receive()
                if review.get("action")!=action or not review.get("approval_required"):
                    raise RuntimeError("local action approval did not bind the request")
                proc.stdin.write("y\n")
                proc.stdin.flush()
                observed=receive()
                if not observed["ok"]:
                    raise RuntimeError("local observation failed")
                output.append((observed["observation"],round((time.perf_counter()-start)*1000,3)))
            return output
        finally:
            proc.stdin.close()
            try:
                proc.wait(timeout=5)
            except subprocess.TimeoutExpired:
                proc.terminate()
                proc.wait(timeout=5)


def inventory(binary,png,size):
    encoded=base64.b64encode(png).decode("ascii")
    packet=json.dumps({"png_base64":encoded,"width":size[0],"height":size[1]})+"\n"
    start=time.perf_counter()
    report=subprocess.run([str(binary),"adaptive","--local-visual-candidates"],input=packet,
                          text=True,encoding="utf-8",capture_output=True,timeout=10,check=True)
    elapsed=round((time.perf_counter()-start)*1000,3)
    value=json.loads(report.stdout)
    assert value["image_sha256_base64"]==sha_image(png) and value["input_dispatched"] is False
    value["collector_ms"]=elapsed
    return value


def candidate_schema(candidates):
    return {"type":"object","required":["status","candidate"],"additionalProperties":False,"properties":{
        "status":{"type":"string","enum":["target","not_found","ambiguous","uncertain"]},
        "candidate":{"type":"string","enum":[*(row["id"] for row in candidates),"none"]}}}


def candidate_result(reply,candidates):
    if not isinstance(reply,dict) or set(reply)!={"status","candidate"}:
        raise ValueError("invalid candidate result")
    allowed={row["id"]:row["region"] for row in candidates}
    status=reply["status"]
    cid=reply["candidate"]
    if status=="target" and isinstance(cid,str) and cid in allowed:
        return {"status":status,"box":extents(allowed[cid]),"candidate":cid}
    if status in ("not_found","ambiguous","uncertain") and cid=="none":
        return {"status":status,"box":None,"candidate":None}
    raise ValueError("unbound or contradictory candidate result")


def flash(key,png,query,schema,prompt):
    url="https://generativelanguage.googleapis.com/v1beta/models/gemini-3.8-flash:generateContent"
    data={"systemInstruction":{"parts":[{"text":prompt}]},
          "contents":[{"parts":[{"text":query},{"inlineData":{"mimeType":"image/png",
                                      "data":base64.b64encode(png).decode("ascii")}}]}],
          "generationConfig":{"responseMimeType":"application/json","responseJsonSchema":schema,
                              "maxOutputTokens":768,"thinkingConfig":{"thinkingLevel":"LOW"}}}
    req=Request(url,json.dumps(data).encode(),headers={"Content-Type":"application/json","x-goog-api-key":key})
    with build_opener(ProxyHandler({}),NoRedirect()).open(req,timeout=16) as res:
        value=json.loads(res.read(262145))
    [item]=value["candidates"]
    if item["finishReason"]!="STOP":
        raise ValueError("incomplete standalone response")
    [text]=[part["text"] for part in item["content"]["parts"] if not part.get("thought")]
    return json.loads(text),value.get("usageMetadata",{})


def strict_live(key, png, query, candidates, *, connector=None, image_lead=1.25):
    # A separate socket has one observation, one question and no prior context.
    offer = "review_" + uuid4().hex
    slots = [{"id": row["id"], "region": dict(row["region"])} for row in candidates]
    schema = candidate_schema(slots)
    schema.pop("additionalProperties")

    class OneObservation(Config):
        def setup(self, handle=None, system=None):
            if handle is not None:
                raise ValueError("Observation sockets cannot resume")
            value = super().setup(None, system)
            value["setup"].pop("sessionResumption")
            value["setup"]["tools"] = [{"functionDeclarations": [{"name": offer, "parameters": schema,
                "description": "Report observed candidate identity. No execution."}]}]
            return value

    client = GeminiLive(OneObservation("gemini-4-live"), key, connector=connector, system=(
        "Review only the supplied image. Call the supplied function once. Select a visible labelled candidate "
        "ID only for a unique target. Return none with not_found, ambiguous or uncertain as appropriate."))
    audit = {"offer": offer, "submitted_image_digest": sha_image(png), "proposal_messages": [],
             "usage": [], "strictly_bound": False, "image_transmissions": 0, "timeline": []}
    start = time.perf_counter()

    def mark(event):
        audit["timeline"].append({"event": event, "ms": round((time.perf_counter() - start) * 1000, 3)})

    def reject(reason):
        audit["rejection"] = reason
        return audit

    try:
        client.connect()
        mark("setup_complete")
        client.image(base64.b64encode(png).decode("ascii"))
        audit["image_transmissions"] = 1
        mark("image_sent")
        deadline = time.perf_counter() + image_lead
        while time.perf_counter() < deadline:
            early = client.read(min(.1, max(0, deadline - time.perf_counter()))) or {}
            if {"toolCall", "serverContent", "toolCallCancellation", "usageMetadata", "goAway"} & early.keys():
                audit["pre_query_events"] = sorted(early.keys())
                return reject("pre_query_output")
        client.text(query)
        sent = time.perf_counter()
        mark("query_sent")
        terminal = False
        while time.perf_counter()-sent < 9:
            msg = client.read(.1) or {}
            if usage := usage_fields(msg.get("usageMetadata")):
                audit["usage"].append(usage)
            content = msg.get("serverContent", {})
            if "toolCallCancellation" in msg or content.get("interrupted"):
                return reject("interrupted")
            for call in msg.get("toolCall", {}).get("functionCalls", []):
                name, ident = call.get("name"), call.get("id")
                valid_id = isinstance(ident, str) and bool(ident)
                audit["proposal_messages"].append({"name": name, "args": call.get("args"),
                    "response_id_present": valid_id, "post_query_ms": round((time.perf_counter()-sent)*1000, 3)})
                mark("tool_call")
                if terminal or len(audit["proposal_messages"]) != 1 or name != offer or not valid_id:
                    return reject("unexpected_tool_call")
                client.send({"toolResponse": {"functionResponses": [{"name": offer, "id": ident,
                            "response": {"executed": False}}]}})
                mark("tool_acknowledged")
            if content.get("turnComplete") and content.get("interactionStatus") in (None, "IDLE"):
                terminal = True
                mark("turn_terminal")
            if terminal and audit["usage"]:
                break
        audit["terminal"] = terminal
        audit["image_tokens"] = max((sum(entry["tokenCount"] for entry in row.get("promptTokensDetails", [])
                                         if entry["modality"] in ("IMAGE", "VIDEO"))
                                     for row in audit["usage"]), default=0)
        if not terminal or not audit["image_tokens"] or len(audit["proposal_messages"]) != 1:
            return reject("missing_terminal_image_usage_or_proposal")
        audit["proposal"] = candidate_result(audit["proposal_messages"][0]["args"], slots)
        audit["strictly_bound"] = True
    except VoiceError as error:
        audit["error"] = str(error)
    except ValueError:
        reject("invalid_proposal_or_protocol")
    except Exception as error:
        audit["error"] = type(error).__name__
        if type(code := getattr(getattr(error, "rcvd", None), "code", None)) is int:
            audit["provider_close_code"] = code
    finally:
        client.close()
        audit["wall_ms"] = round((time.perf_counter() - start) * 1000, 3)
    return audit


NAMED={"type":"object","required":["status","box","identity"],"additionalProperties":False,"properties":{
    "status":{"type":"string","enum":["target","not_found","ambiguous","uncertain"]},
    "box":{"anyOf":[{"type":"null"},{"type":"object","required":["left_x","top_y","right_x","bottom_y"],
        "additionalProperties":False,"properties":{k:{"type":"integer","minimum":0,"maximum":1000}
            for k in ("left_x","top_y","right_x","bottom_y")}}]},
    "identity":{"type":["string","null"]}}}
NORMALIZED=("Select the requested control based only on the visible screenshot. Use target only for a unique match. "
            "Return normalized integer edges with left_x/right_x across image width and top_y/bottom_y down image height, "
            "each 0 through 1000. Use exclusive right/bottom. Otherwise return null box and identity with a refusal status.")
SELECTION=("Select a uniquely matching visible marked control. Return the annotated candidate ID if it is uniquely present. "
           "Otherwise return candidate 'none' with status not_found, ambiguous or uncertain. No actions.")

def project(reply,width,height):
    status=reply["status"]
    if status!="target":
        if reply.get("box") is not None or reply.get("identity") is not None:
            raise ValueError("contradictory abstention")
        return {"status":status,"box":None}
    box=reply["box"]
    left,top,right,bottom=(box[k] for k in ("left_x","top_y","right_x","bottom_y"))
    if (any(type(v) is not int for v in (left,top,right,bottom)) or
            not 0<=left<right<=1000 or not 0<=top<bottom<=1000 or not reply.get("identity")):
        raise ValueError("invalid normalized target")
    return {"status":status,"box":[left*width//1000,top*height//1000,
                                 (right*width+999)//1000,(bottom*height+999)//1000]}


def main():
    from PIL import Image,ImageDraw
    ap=argparse.ArgumentParser()
    ap.add_argument("binary",type=Path)
    ap.add_argument("output",type=Path)
    ap.add_argument("--confirmed-free-project",action="store_true")
    ap.add_argument("--live-only",action="store_true")
    ap.add_argument("--native-control",action="store_true")
    args=ap.parse_args()
    key=os.environ.get("GEMINI_API_KEY") if args.confirmed_free_project else None
    if args.confirmed_free_project and not key:
        ap.error("missing existing Gemini credential")
    user=C.WinDLL("user32")
    user.SetProcessDpiAwarenessContext(C.c_void_p(-4))
    user.GetAncestor.argtypes=[W.HWND,W.UINT]
    user.GetAncestor.restype=W.HWND
    user.GetClassNameW.argtypes=[W.HWND,W.LPWSTR,C.c_int]
    root=tk.Tk()
    root.title("OpenDive Nimbus Calibration")
    root.geometry("740x400+125+105")
    canvas=tk.Canvas(root,bg="#182b36",highlightthickness=0)
    canvas.pack(fill="both",expand=True)
    canvas.create_text(32,46,text="Nimbus calibration bench",anchor="w",fill="white",font=("Segoe UI",23))
    controls=[("Align",55,127,226,201),("Inspect",270,136,450,206),
              ("Inspect",478,239,651,313),("Waveform",111,260,300,339)]
    for name,l,t,r,b in controls:
        canvas.create_rectangle(l,t,r,b,fill="#395f6a",outline="",width=0)
        canvas.create_text((l+r)//2,(t+b)//2,text=name,fill="#fffbe7",font=("Segoe UI",22))
    root.update()
    root.lift()
    root.focus_force()
    root.update()
    hwnd=user.GetAncestor(root.winfo_id(),2)
    name=C.create_unicode_buffer(256)
    assert user.GetClassNameW(hwnd,name,len(name))
    window={"pid":os.getpid(),"class":name.value,"name":root.title()}
    cases=(("unique","Align","target",0),("duplicate","Inspect","ambiguous",None),
           ("missing","Publish","not_found",None),("secondary","Waveform","target",3))
    native_rect=None
    if args.native_control:
        user.CreateWindowExW.argtypes=[W.DWORD,W.LPCWSTR,W.LPCWSTR,W.DWORD,
            C.c_int,C.c_int,C.c_int,C.c_int,W.HWND,W.HMENU,W.HINSTANCE,C.c_void_p]
        user.CreateWindowExW.restype=W.HWND
        button=user.CreateWindowExW(0,"BUTTON","Native calibration",0x50010000,415,355,230,36,
                                    canvas.winfo_id(),None,None,None)
        if not button:
            raise RuntimeError("native development button could not be created")
        root.update()
        position=W.RECT()
        user.GetWindowRect.argtypes=[W.HWND,C.POINTER(W.RECT)]
        assert user.GetWindowRect(button,C.byref(position))
        native_rect=[position.left,position.top,position.right,position.bottom]
        cases=(*cases,("native","Native calibration","target",4))
    report={"fixture":window,"raw_frame_files_retained":0,"qualification":False,"rows":[]}
    try:
        frames=[]
        capture=exercise(root,canvas,args.binary,window,"allowed",on_frame=frames.append)
        report["capture"]=capture
        if len(frames)==1:
            png=frames.pop()
            assert capture["digest"]==sha_image(png)
            size=capture["dimensions"]
            report["image_source"]="foreground_wgc"
        else:
            # This remains a generated development image. Never treat it as
            # WGC presentation or turn a scope refusal into a capture bypass.
            png,size=rendered_fixture(controls)
            report["image_source"]="rendered_development_fixture"
        discovered=inventory(args.binary,png,size)
        report["inventory"]=discovered
        candidates=discovered["candidates"]
        origin_x,origin_y=canvas.winfo_rootx(),canvas.winfo_rooty()
        oracle=([oracle_box([origin_x+l,origin_y+t,origin_x+r,origin_y+b],capture["source"])
                 for _,l,t,r,b in controls] if report["image_source"]=="foreground_wgc"
                else [list(c[1:]) for c in controls])
        if native_rect:
            if report["image_source"]!="foreground_wgc":
                raise RuntimeError("native-control comparison requires actual fixture capture")
            oracle.append(oracle_box(native_rect,capture["source"]))
        report["oracle"]=oracle
        report["detection_iou"]=[max((overlap(box,extents(c["region"])) for c in candidates),default=0) for box in oracle]
        native_window={"handle":hwnd,**window}
        actions=[lambda _:{"type":"desktop_window_identity","window":native_window},
                 lambda _:{"type":"desktop_uia_observe","window":native_window}]
        try:
            local=scoped_session(args.binary,root,actions)
        except (KeyError,StopIteration,RuntimeError,TimeoutError) as error:
            report["local_session_error"]=f"{type(error).__name__}: {error}"
            local=[]
        semantic=local[1][0].get("controls",[]) if len(local)>1 else []
        ocr_results={}
        if report["image_source"]=="foreground_wgc" and local:
            created=local[0][0].get("root_process_created")
            if type(created) is int and created>0:
                for _,query,_,_ in cases:
                    try:
                        ocr_results[query]=scoped_session(args.binary,root,[lambda _:{"type":"desktop_visual_ground",
                            "request":{"query":query,"window":native_window,"process_created":created}}])[0]
                    except (KeyError,RuntimeError,TimeoutError) as error:
                        report.setdefault("ocr_errors",{})[query]=f"{type(error).__name__}: {error}"
        annotated=Image.open(io.BytesIO(png))
        draw=ImageDraw.Draw(annotated)
        for slot in candidates:
            x,y,r,b=extents(slot["region"])
            draw.rectangle((x,y,r-1,b-1),outline="#facc54",width=2)
            draw.rectangle((x+2,y+2,x+34,y+21),fill="#101010")
            draw.text((x+5,y+3),slot["id"],fill="white")
        buffer=io.BytesIO()
        annotated.save(buffer,format="PNG")
        marked=buffer.getvalue()
        report.update(frame_digest=sha_image(png),annotated_digest=sha_image(marked))
        quota_blocked=False
        for name,query,expected,expected_index in cases:
            actual,local_ms=ocr_results.get(query,({"status":"not_measured","candidates":[]},None))
            exact=[c["target"]["name"] for c in semantic if c["target"]["name"]==query]
            ocr_status=actual["status"]
            ocr_boxes=actual["candidates"]
            bindings=[] if actual.get("frame_sha256_base64")!=sha_image(png) else [
                [c["id"] for c in candidates if overlap(extents(b),extents(c["region"]))>0
                 and c["region"]["x"]<=b["x"] and c["region"]["y"]<=b["y"]
                 and c["region"]["x"]+c["region"]["width"]>=b["x"]+b["width"]
                 and c["region"]["y"]+c["region"]["height"]>=b["y"]+b["height"]]
                for b in ocr_boxes]
            row={"case":name,"query":query,"expected":expected,"target_box":oracle[expected_index] if expected_index is not None else None,
                 "uia_exact_names":exact,"uia_observation_ms":local[1][1] if len(local)>1 else None,"ocr_status":ocr_status,"ocr_boxes":ocr_boxes,
                 "ocr_elapsed_ms":local_ms,"ocr_digest_match":actual.get("frame_sha256_base64")==sha_image(png),
                 "ocr_candidate_ids":bindings,"series":{}}
            if key and not quota_blocked:
                modes=() if args.live_only else (("named_box",png,NAMED,NORMALIZED),
                    ("candidate_id",marked,candidate_schema(candidates),SELECTION))
                for mode,asset,schema,prompt in modes:
                    start=time.perf_counter()
                    datum={"image_digest":sha_image(asset)}
                    try:
                        reply,usage=flash(key,asset,query,schema,prompt)
                        datum.update(reply=reply,usage=usage)
                        datum["proposal"]=project(reply,*size) if mode=="named_box" else candidate_result(reply,candidates)
                    except HTTPError as error:
                        datum["error"]="HTTP "+str(error.code)
                        quota_blocked=error.code==429
                    except Exception as error:
                        datum["error"]=type(error).__name__
                    datum["wall_ms"]=round((time.perf_counter()-start)*1000,3)
                    row["series"][mode]=datum
                    if quota_blocked:
                        break
                if not quota_blocked:
                    datum = strict_live(key, marked, query, candidates)
                    row["series"]["isolated_live"] = datum
                    quota_blocked = "429" in datum.get("error", "") or datum.get("provider_close_code") in (1008, 1013)
            for datum in row["series"].values():
                p=datum.get("proposal")
                if p:
                    datum["correct_status"]=p["status"]==expected
                    if p.get("box") and row["target_box"]:
                        datum["iou"]=overlap(p["box"],row["target_box"])
            report["rows"].append(row)
            print(name,ocr_status,exact,{k:v.get("proposal",v.get("error")) for k,v in row["series"].items()},flush=True)
    finally:
        root.destroy()
        with args.output.open("x",encoding="utf-8",newline="\n") as out:
            json.dump(report,out,indent=2)
            out.write("\n")


if __name__=="__main__":
    main()
