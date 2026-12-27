"""Exactly one synthetic screenshot and one image-bearing inference per new Live session."""
import base64
import io
import json
import sys
import time
from PIL import Image, ImageDraw, ImageFont
from brains import GeminiLive, LiveConfig, LIVE, HERE, saved_key

HIGH = "MEDIA_RESOLUTION_HIGH"
SAMPLES = [(1920,1020,"Cedar"),(1280,800,"Orchid"),(1920,1080,"Willow")]
QUESTION = "Say only the word on the blue button. Do not call any other tools."


def sample(w,h,label):
    im = Image.new("RGB",(w,h),"#f4f5f6")
    draw = ImageDraw.Draw(im)
    draw.rounded_rectangle((w//2-135,h//2-45,w//2+135,h//2+45),10,"#0057ab")
    draw.text((w//2,h//2),label,fill="white",anchor="mm",font=ImageFont.truetype("segoeuib.ttf",30))
    out = io.BytesIO()
    im.save(out,format="PNG")
    return {"mimeType":"image/png","data":base64.b64encode(out.getvalue()).decode()}


def test(mode,w,h,label):
    image=sample(w,h,label)
    system="Follow the request exactly."
    if mode=="tool":
        system="Call read_controls once. Then answer from the returned picture without further tools."
    config=LiveConfig(LIVE,thinking="MINIMAL")
    row=dict(mode=mode,model=LIVE,resolution=config.setup()["setup"]["generationConfig"]["mediaResolution"],
             width=w,height=h,label=label,pictures=0,calls=0,words="",usage=[])
    client=GeminiLive(config,saved_key(),system=system)
    try:
        client.connect()
        if mode=="tool":
            client.text("Use read_controls now. "+QUESTION)
        elif mode in ("realtime","video"):
            frame={"video":image}
            if mode=="realtime":
                frame["mediaResolution"]=HIGH
            client.send({"realtimeInput":frame})
            row["pictures"]=1
            time.sleep(1)
            client.text(QUESTION)
        else:
            raise ValueError(mode)
        deadline=time.monotonic()+25
        while time.monotonic()<deadline:
            msg=client.read(.2) or {}
            if msg.get("usageMetadata"):
                row["usage"].append(msg["usageMetadata"])
            calls=msg.get("toolCall",{}).get("functionCalls",[])
            if calls:
                row["calls"]+=len(calls)
                if row["pictures"] or len(calls)!=1 or calls[0]["name"]!="read_controls":
                    row["error"]="unexpected call"
                    break
                response={"id":calls[0]["id"],"name":"read_controls","response":{"output":QUESTION},
                          "parts":[{"inlineData":image}]}
                client.send({"toolResponse":{"functionResponses":[response]}})
                row["pictures"]=1
            content=msg.get("serverContent",{})
            row["words"]+=content.get("outputTranscription",{}).get("text","")
            if content.get("turnComplete"):
                break
        else:
            row["error"]="timed out"
    except Exception as exc:
        row["error"]=type(exc).__name__
    finally:
        client.close()
    final=(row["usage"] or [{}])[-1]
    row["image_tokens"]=sum(t["tokenCount"] for t in final.get("promptTokensDetails",[]) if t["modality"]=="IMAGE")
    row["passed"]=bool(row["pictures"]==1 and row["image_tokens"]>=500 and not row.get("error"))
    print(json.dumps(row),flush=True)
    with (HERE/"resolution.jsonl").open("a",encoding="utf8") as f:
        print(json.dumps(row),file=f)
    return row["passed"]


if __name__=="__main__":
    for i in sys.argv[2:]:
        if not test(sys.argv[1],*SAMPLES[int(i)]):
            sys.exit(1)
