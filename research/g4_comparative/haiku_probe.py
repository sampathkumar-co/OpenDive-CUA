"""Probe provider request compatibility through the authorized Kaggle SDK."""
import json
import time
from collections.abc import Iterator
from pathlib import Path

import kaggle_benchmarks as kbench
from kaggle_benchmarks import actors, messages


@kbench.task(name="opendive-g4-haiku-proxy-probe")
def evaluate(llm):
    prompt="Look at this synthetic color and render console. Return only the caption of the button that opens earlier versions."
    pic=kbench.content_types.images.from_base64(IMAGE)
    tests=("text_plain","image_plain","image_seeded","image_stream")
    successes=0
    for mode in tests:
        query=prompt if mode!="text_plain" else "Reply with the single word ready."
        history=[messages.Message(sender=actors.user,content=query)]
        if mode!="text_plain":
            history.insert(0,messages.Message(sender=actors.user,content=pic))
        row={"mode":mode,"backend_model":getattr(llm,"model","")}
        start=time.perf_counter()
        old=llm.stream_responses
        llm.stream_responses=mode=="image_stream"
        try:
            kwargs={"seed":0} if mode=="image_seeded" else {}
            reply=llm.invoke(history,system=None,**kwargs)
            pieces=[]
            seq=isinstance(reply,Iterator)
            for part in reply if seq else [reply]:
                if part.content and not pieces and seq:
                    row["ttft_visible_ms"]=(time.perf_counter()-start)*1000
                if part.content:
                    pieces.append(part.content)
            row.update(text="".join(pieces),stream_delivered=seq)
            successes+=bool(pieces)
        except Exception as error:
            row.update(error=type(error).__name__,detail=str(error)[:500])
        finally:
            llm.stream_responses=old
        row["elapsed_ms"]=(time.perf_counter()-start)*1000
        with Path("proxy-probe.jsonl").open("a",encoding="utf8") as out:
            print(json.dumps(row,ensure_ascii=True),file=out)
        print(json.dumps(row,ensure_ascii=True),flush=True)
    return successes/len(tests)


evaluate.run(kbench.llm)
