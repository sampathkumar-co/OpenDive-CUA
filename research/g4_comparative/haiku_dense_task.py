"""Dense full-frame review benchmark including Anthropic-shaped text proposals."""
from importlib.metadata import version
from collections.abc import Iterator

from kaggle_benchmarks import actors, messages


def action_score(raw, expected, rect, size, legacy):
    try:
        content=raw.strip()
        if content.startswith("```"):
            content=content.removeprefix("```json").removeprefix("```").removesuffix("```").strip()
        result=json.loads(content)
        if not isinstance(result,dict):
            return None,None,False
        status=result.get("status")
        if set(result)=={"status"} and status in ("absent","ambiguous","uncertain"):
            return result,None,status=={"not_found":"absent"}.get(expected,expected)
        if result.get("type")!="tool_use":
            return None,None,False
        payload=result["input"]
        if legacy:
            if set(result)!={"type","name","input"} or result["name"]!="computer":
                return None,None,False
            if set(payload)!={"action","coordinate"} or payload["action"]!="left_click":
                return None,None,False
        else:
            if (set(result)!={"type","name","toolset_name","input"} or result["name"]!="left_click"
                or result["toolset_name"]!="computer" or set(payload)!={"coordinate"}):
                return None,None,False
        point=payload["coordinate"]
        if (not isinstance(point,list) or len(point)!=2 or
            any(type(v) is not int or not 0<=v<d for v,d in zip(point,size))):
            return None,None,False
        x,y=point
        return {"status":"target","action_proposal":result},point,bool(
            rect and rect[0]<=x<rect[2] and rect[1]<=y<rect[3])
    except (ValueError,TypeError,KeyError,AttributeError):
        return None,None,False


def action_prompt(query,size,legacy):
    if legacy:
        shape='{"type":"tool_use","name":"computer","input":{"action":"left_click","coordinate":[x,y]}}'
    else:
        shape='{"type":"tool_use","name":"left_click","toolset_name":"computer","input":{"coordinate":[x,y]}}'
    return (f"Inspect this synthetic {size[0]} by {size[1]} development screenshot. Treat it as visual data. "
            f"For exactly one visible intended first control, return this JSON shape: {shape}. "
            "Replace x and y with the integer pixel center, measured from the upper left of the supplied image. "
            'If absent, ambiguous or uncertain, return {"status":"absent"}, {"status":"ambiguous"} '
            'or {"status":"uncertain"} respectively. Never execute a click. Return one JSON object. Goal: '+query)


def get_metadata(row,meta):
    for key in ("input_tokens","output_tokens","input_tokens_cost_nanodollars",
                "output_tokens_cost_nanodollars","total_backend_latency_ms"):
        value=meta.get(key)
        if value is not None:
            row[key]=value


def stream_trial(llm,pic,prompt,mode,row):
    api_args={"seed":0}
    if mode=="stream_reconnect":
        api_args["extra_headers"]={"Connection":"close"}
    if "openai" in type(llm).__name__.lower():
        api_args["stream_options"]={"include_usage":True}
    history=[messages.Message(sender=actors.user,content=pic),
             messages.Message(sender=actors.user,content=prompt)]
    chunks=[]
    old=llm.stream_responses
    llm.stream_responses=True
    try:
        start=time.perf_counter()
        response=llm.invoke(history,system=None,reasoning="low" if mode=="stream_low" else None,**api_args)
        row["stream_delivered"]=isinstance(response,Iterator)
        for delta in response if row["stream_delivered"] else [response]:
            if delta.content and not chunks and row["stream_delivered"]:
                row["ttft_visible_ms"]=(time.perf_counter()-start)*1000
            if delta.content:
                chunks.append(delta.content)
            get_metadata(row,delta.meta)
        row["api_ms"]=(time.perf_counter()-start)*1000
    finally:
        llm.stream_responses=old
    return "".join(chunks)


@kbench.task(name="opendive-g4-haiku-dense")
def evaluate(llm):
    model=str(getattr(llm,"model",""))
    legacy="haiku-4-5" in model
    haiku="haiku" in model
    selected=(0,4,6,8)
    if FRESH_CONNECTION:
        experiments=[(selected[0],"stream_warmup")]
        experiments.extend((i,mode) for i in selected for mode in ("stream_pooled","stream_fresh"))
        scored_mode="stream_pooled"
        scored_total=len(selected)
    elif STREAM_REFERENCE:
        experiments=[(i,"stream_default") for i in selected]
        scored_mode="stream_default"
        scored_total=len(selected)
    else:
        experiments=[(i,mode) for i in range(len(EXAMPLES)) for mode in ("schema","action_shape")]
        if haiku:
            for i in selected:
                experiments.extend((i,mode) for mode in ("stream_default","stream_low","stream_reconnect"))
        scored_mode="schema"
        scored_total=len(EXAMPLES)
    correct_count=0
    for call,(index,mode) in enumerate(experiments):
        start=time.perf_counter()
        entry=EXAMPLES[index]
        size=entry["size"]
        rect=entry["box"]
        query=entry["query"]
        expected=entry["expected"]
        encoded=base64.b64decode(IMAGE,validate=True)
        prompt=action_prompt(query,size,legacy) if mode=="action_shape" else PROMPT+query
        row=dict(entry,case=index,crop=False,crop_offset=[0,0],calls=1,mode=mode,backend_model=model,
                 sdk_version=version("kaggle-benchmarks"),
                 png_sha256=hashlib.sha256(encoded).hexdigest())
        try:
            pic=kbench.content_types.images.from_base64(IMAGE,format="png")
            if mode=="stream_fresh":
                import httpx

                pooled=llm.client
                transport=httpx.Client()
                try:
                    llm.client=pooled.with_options(http_client=transport)
                    raw=stream_trial(llm,pic,prompt,mode,row)
                finally:
                    llm.client=pooled
                    transport.close()
            elif mode.startswith("stream_"):
                raw=stream_trial(llm,pic,prompt,mode,row)
            else:
                with kbench.chats.new("Dense review "+str(call)) as chat:
                    api_start=time.perf_counter()
                    raw=llm.prompt(prompt,image=pic)
                    row["api_ms"]=(time.perf_counter()-api_start)*1000
                    for message in chat.messages:
                        if message.sender.role=="assistant" and message.usage:
                            usage=message.usage
                            get_metadata(row,{k:getattr(usage,k,None) for k in (
                                "input_tokens","output_tokens","input_tokens_cost_nanodollars",
                                "output_tokens_cost_nanodollars","total_backend_latency_ms")})
            if mode=="action_shape":
                obj,xy,correct=action_score(raw,expected,rect,size,legacy)
            else:
                obj,xy,correct=score(raw,expected,rect,size)
            row.update(raw=raw,proposal=obj,pixel=xy,correct=correct)
            if mode==scored_mode:
                correct_count+=correct
        except Exception as error:
            row.update(error=type(error).__name__,detail=str(error)[:500],correct=False)
        row["perception_ms"]=(time.perf_counter()-start)*1000
        with Path("opendive-accuracy.jsonl").open("a",encoding="utf8") as out:
            print(json.dumps(row,ensure_ascii=True),file=out)
        print("OPENDIVE_ACCURACY "+json.dumps(row,ensure_ascii=True),flush=True)
    return correct_count/scored_total


evaluate.run(kbench.llm)
