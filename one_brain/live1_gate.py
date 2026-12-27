"""Five fresh Gemini Live 1 LOW tool-call trials on generated pictures."""
import json
import time
from pathlib import Path
from agent import TaskConfig
from brains import GeminiLive,saved_key
from resolution import sample

HERE=Path(__file__).resolve().parent
def trial(label):
    config=TaskConfig("gemini-live-1",thinking="LOW")
    client=GeminiLive(config,saved_key(),system="Use click_name to select the named button. This is a simulation; you must make a real function call.")
    row=dict(model="gemini-live-1",thinking="LOW",label=label,called=False,statuses=[],words="",seconds=None)
    start=time.monotonic()
    try:
        client.connect()
        client.send({"realtimeInput":{"video":sample(1920,1020,label)}})
        time.sleep(1.2)
        client.send({"realtimeInput":{"text":"Click the blue button named "+label+". Call click_name with id 1. Do not merely say it."}})
        deadline=time.monotonic()+90
        while time.monotonic()<deadline:
            m=client.read(.2) or {}
            if m.get("usageMetadata"):row["usage"]=m["usageMetadata"]
            c=m.get("serverContent",{})
            row["words"]+=c.get("outputTranscription",{}).get("text","")
            if c.get("interactionStatus"):row["statuses"].append(c["interactionStatus"])
            calls=m.get("toolCall",{}).get("functionCalls",[])
            if calls:
                row["calls"]=calls
                row["called"]=any(x.get("name")=="click_name" for x in calls)
                client.send({"toolResponse":{"functionResponses":[{"id":x["id"],"name":x["name"],
                    "response":{"simulated":True,"result":"recorded"}} for x in calls]}})
            if c.get("turnComplete") and c.get("interactionStatus")=="IDLE":break
        else:row["error"]="timeout"
    except Exception as e:row["error"]=type(e).__name__+": "+str(e)
    finally:
        client.close()
        row["seconds"]=round(time.monotonic()-start,2)
        with (HERE/"live1_gate.jsonl").open("a",encoding="utf8") as f:print(json.dumps(row),file=f)
    print(row["label"],row["called"],row["seconds"],row.get("error",""),flush=True)
    return row

if __name__=="__main__":
    for label in ("Cedar","Orchid","Maple","Willow","Azure"):
        row=trial(label)
        if "429" in row.get("error",""):break
