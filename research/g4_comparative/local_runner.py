'''Run the same generated full/crop cases against a local llama.cpp server.'''
import argparse
import json
import os
from pathlib import Path
import secrets
import socket
import subprocess
import time
import urllib.request

def run(server,weights,vision,result,server_log,*,image_min_tokens=None,device=None,timeout=35):
    source=Path(__file__).with_name("api_context.py").read_text("utf8")
    source=source.split("@kbench.task",1)[0].replace("import kaggle_benchmarks as kbench\n","")
    helpers={}
    exec(compile(source,"local-fixture","exec"),helpers)
    with open(server_log,"w",encoding="utf8") as log, open(result,"w",encoding="utf8") as out:
        with socket.socket() as reservation:
            reservation.bind(("127.0.0.1",0))
            port=str(reservation.getsockname()[1])
        endpoint="http://127.0.0.1:"+port
        start=time.perf_counter()
        options=[server,"-m",weights,"--mmproj",vision,"--host","127.0.0.1","--port",port,
                 "-ngl","999","-c","4096","-np","1","--no-webui","--reasoning-budget","0"]
        if image_min_tokens is not None:
            options.extend(["--image-min-tokens",str(image_min_tokens)])
        if device is not None:
            options.extend(["--device",device])
        api_key=secrets.token_urlsafe(32)
        proc=subprocess.Popen(options,stdout=log,stderr=log,env=dict(os.environ,LLAMA_API_KEY=api_key),
                              creationflags=getattr(subprocess,"CREATE_NO_WINDOW",0))
        opener=urllib.request.build_opener(urllib.request.ProxyHandler({}))
        def emit(row):
            print(json.dumps(row,ensure_ascii=True),file=out,flush=True)
            print(json.dumps(row,ensure_ascii=True),flush=True)
        try:
            for _ in range(80):
                if proc.poll() is not None:
                    raise RuntimeError("llama-server exited during setup")
                try:
                    opener.open(endpoint+"/health",timeout=1).close()
                    break
                except OSError:
                    time.sleep(.5)
            else:
                raise TimeoutError("llama-server readiness")
            emit(dict(model="Holo 3.1 0.8B Q4_K_M",init_ms=(time.perf_counter()-start)*1000,
                      image_min_tokens=image_min_tokens,device=device,client_timeout_seconds=timeout))
            import base64
            import io
            for i,(layout,scale,query,expected,target) in enumerate(helpers["CASES"]):
                for crop in (False,True):
                    start=time.perf_counter()
                    image,boxes=helpers["render"](layout,scale)
                    rect=boxes[target] if target is not None else None
                    offset=(0,0)
                    if crop:
                        v={"audio":(35,75,918,455),"files":(46,120,917,434),
                           "editor":(245,417,724,492),"menu":(89,140,374,386)}[layout]
                        a,b,c,d=(n*scale for n in v)
                        offset=(a,b)
                        image=image.crop((a,b,c,d))
                        if rect is not None:rect=[rect[0]-a,rect[1]-b,rect[2]-a,rect[3]-b]
                    stream=io.BytesIO()
                    image.save(stream,format="PNG")
                    import hashlib
                    encoded=stream.getvalue()
                    image_url="data:image/png;base64,"+base64.b64encode(encoded).decode()
                    data=dict(temperature=0,max_tokens=150,cache_prompt=False,
                            messages=[dict(role="user",content=[
                            dict(type="image_url",image_url=dict(url=image_url)),
                            dict(type="text",text=helpers["PROMPT"]+query)])])
                    row=dict(case=i,layout=layout,scale=scale,query=query,expected=expected,
                             box=rect,crop=crop,crop_offset=offset,size=image.size,calls=1,
                             model="Holo 3.1 0.8B Q4_K_M",image_min_tokens=image_min_tokens,
                             cold=i==0 and not crop,
                             png_sha256=hashlib.sha256(encoded).hexdigest())
                    try:
                        req=urllib.request.Request(endpoint+"/v1/chat/completions",
                            data=json.dumps(data).encode(),headers={"Content-Type":"application/json",
                                 "Authorization":"Bearer "+api_key})
                        sent=time.perf_counter()
                        with opener.open(req,timeout=timeout) as response:
                            result=json.load(response)
                        row["inference_ms"]=(time.perf_counter()-sent)*1000
                        raw=result["choices"][0]["message"]["content"]
                        proposal,point,correct=helpers["score"](raw,expected,rect,image.size)
                        row.update(raw=raw,proposal=proposal,pixel=point,correct=correct,
                                  input_tokens=result["usage"]["prompt_tokens"],
                                  output_tokens=result["usage"]["completion_tokens"])
                    except Exception as e:
                        row.update(error=type(e).__name__,detail=str(e)[:160],correct=False)
                    row["perception_ms"]=(time.perf_counter()-start)*1000
                    if os.name=="nt":
                        import ctypes as C
                        from ctypes import wintypes as W
                        class Counters(C.Structure):
                            _fields_=[("cb",W.DWORD),("faults",W.DWORD),("peak",C.c_size_t),("current",C.c_size_t),
                                      ("quota",C.c_size_t*4),("page",C.c_size_t),("peakpage",C.c_size_t)]
                        m=Counters()
                        m.cb=C.sizeof(m)
                        if C.windll.psapi.GetProcessMemoryInfo(W.HANDLE(int(proc._handle)),C.byref(m),m.cb):
                            row["peak_working_set_bytes"]=m.peak
                    try:
                        row["gpu_mib_after"]=subprocess.check_output(["nvidia-smi","--query-gpu=memory.used",
                           "--format=csv,noheader,nounits"],text=True,timeout=2).strip()
                    except (OSError,subprocess.SubprocessError):
                        pass
                    emit(row)
        finally:
            proc.terminate()
            proc.wait(timeout=10)

if __name__=="__main__":
    parser=argparse.ArgumentParser(description=__doc__)
    for argument in ("server","weights","vision","result","server_log"):
        parser.add_argument(argument)
    parser.add_argument("--image-min-tokens",type=int)
    parser.add_argument("--device")
    parser.add_argument("--timeout",type=float,default=35)
    run(**vars(parser.parse_args()))
