"""Run frame-bound remote review on a disposable Win32 fixture, with an independent click oracle."""
import argparse
import ctypes as C
from ctypes import wintypes as W
import json
import os
from pathlib import Path
import queue
import subprocess
import tempfile
import threading
import time


MODELS=("gemini-3.8-flash","gemini-3.5-flash-lite")
WINDOW_CLASS="ODProceduralFixture"
WINDOW_TITLE="UEP procedural test"


def bind_user32():
    user=C.WinDLL("user32",use_last_error=True)
    user.FindWindowW.argtypes=[W.LPCWSTR,W.LPCWSTR]
    user.FindWindowW.restype=W.HWND
    user.GetForegroundWindow.restype=W.HWND
    user.SetForegroundWindow.argtypes=[W.HWND]
    user.GetWindowThreadProcessId.argtypes=[W.HWND,C.POINTER(W.DWORD)]
    user.SendMessageTimeoutW.argtypes=[W.HWND,W.UINT,C.c_size_t,C.c_ssize_t,W.UINT,W.UINT,C.POINTER(C.c_size_t)]
    user.SendMessageTimeoutW.restype=C.c_ssize_t
    user.SetWindowPos.argtypes=[W.HWND,W.HWND,C.c_int,C.c_int,C.c_int,C.c_int,W.UINT]
    user.GetWindowRect.argtypes=[W.HWND,C.POINTER(W.RECT)]
    return user


def fixture_message(user,hwnd,number,wparam=0,lparam=0):
    answer=C.c_size_t()
    if not user.SendMessageTimeoutW(hwnd,0x8000+number,wparam,lparam,3,1000,C.byref(answer)):
        raise RuntimeError("independent fixture state unavailable")
    return C.c_ssize_t(answer.value).value


def owned(user,hwnd,pid):
    owner=W.DWORD()
    return bool(hwnd and user.GetWindowThreadProcessId(hwnd,C.byref(owner)) and owner.value==pid
                and user.GetForegroundWindow()==hwnd)


def center(point, source):
    return (source["x"]+point["x"]+point["width"]//2,source["y"]+point["y"]+point["height"]//2)


class Review:
    def __init__(self,user,hwnd,pid,mode,expected_row,dispatch,model):
        self.user,self.hwnd,self.pid=user,hwnd,pid
        self.mode,self.expected_row,self.dispatch=mode,expected_row,dispatch
        self.model=model
        self.window=None
        self.upload=None
        self.acceptance=None
        self.stale_injected=False
        self.click_authorized=False
        self.reviews=[]
        self.prompts=[]

    def scope(self,window):
        return bool(window.get("pid")==self.pid and window.get("class")==WINDOW_CLASS
                    and window.get("name")==WINDOW_TITLE and window.get("handle",self.hwnd)==self.hwnd
                    and owned(self.user,self.hwnd,self.pid))

    def approve(self,prompt):
        graph_prefix="Approve this dependency graph? Each effect needs separate approval. Earlier effects may persist. "
        if prompt.startswith(graph_prefix):
            try:
                nodes=json.loads(prompt[len(graph_prefix):])
            except ValueError:
                nodes=[]
            approved=(isinstance(nodes,list) and len(nodes)==1 and nodes[0].get("id")=="probe" and
                      nodes[0].get("step",{}).get("kind")=="visual_click" and
                      nodes[0]["step"].get("provider")=="remote" and
                      nodes[0]["step"].get("query")==self.query and nodes[0]["step"].get("witness")==self.witness)
            self.prompts.append({"operation":"Approve this dependency graph","allowed":approved})
            return approved
        prefix,_,body=prompt.partition("? ")
        try:
            data=json.loads(body)
        except ValueError:
            self.prompts.append({"operation":prefix,"allowed":False})
            return False
        approved=False
        if prefix=="Discover the exact selected visual window":
            approved=self.window is None and self.scope(data)
            if approved:
                self.window=data
        elif prefix=="Upload this exact approved window image for a proposal":
            endpoint=f"https://generativelanguage.googleapis.com/v1beta/models/{self.model}:generateContent"
            approved=(self.upload is None and self.scope(data.get("window",{})) and
                      data.get("destination",{}).get("endpoint")==endpoint and data.get("query")==self.query and
                      data.get("fallback") is False and data.get("authority")=="review_only" and
                      data.get("image_sha256_base64")==data.get("transmitted_sha256_base64"))
            if approved:
                self.upload=data
        elif prefix=="Accept this reviewed target and outcome witness":
            candidate=data.get("candidate",{})
            valid=(self.upload and self.scope(self.upload["window"]) and data.get("query")==self.query and
                   data.get("witness")==self.witness and candidate.get("authority")=="proposal_only" and
                   candidate.get("frame_sha256_base64")==self.upload["image_sha256_base64"])
            expected=False
            if valid and self.expected_row is not None:
                box=[fixture_message(self.user,self.hwnd,91,self.expected_row,i) for i in range(4)]
                x,y=center(candidate["target"],self.upload["source"])
                expected=box[0]+2<=x<box[2]-2 and box[1]+2<=y<box[3]-2
            self.reviews.append({"proposal":data,"expected_target_center":expected})
            approved=bool(valid and expected and self.dispatch)
            if approved:
                self.acceptance=candidate
        elif prefix=="Approve exact scoped visual operation":
            action=data.get("type")
            request=data.get("request",data)
            approved=self.scope(request.get("window",{})) and action in ("desktop_window_identity","desktop_visual_model_image")
            if action=="desktop_visual_click":
                accepted=self.acceptance or {}
                approved=(not self.click_authorized and self.scope(request.get("window",{})) and bool(accepted) and
                          request.get("target")==accepted.get("target") and
                          request.get("frame_sha256_base64")==accepted.get("frame_sha256_base64") and
                          request.get("witness")==self.witness and request.get("source")==self.upload["source"])
                if approved:
                    self.click_authorized=True
                if approved and self.mode=="stale":
                    before=W.RECT()
                    if not self.user.GetWindowRect(self.hwnd,C.byref(before)) or not self.user.SetWindowPos(
                        self.hwnd,None,before.left+37,before.top+19,0,0,0x0001|0x0004|0x0010
                    ):
                        raise RuntimeError("could not inject the owned fixture move")
                    self.stale_injected=True
        self.prompts.append({"operation":prefix,"allowed":bool(approved)})
        return bool(approved)


def workflow(binary,base,review,key):
    workspace=base/"workspace"
    cache=base/"cache"
    workspace.mkdir()
    cache.mkdir()
    request={"intent":"Operate the owned calibration fixture only","use_skills":False,"learn":False,
             "desktop":{"label":"Owned calibration fixture",
                        "window":{"pid":review.pid,"class":WINDOW_CLASS,"name":WINDOW_TITLE}},
             "graph":[{"id":"probe","step":{"kind":"visual_click","provider":"remote",
                                           "query":review.query,"witness":review.witness}}]}
    spec=base/"request.json"
    spec.write_text(json.dumps(request),encoding="utf-8")
    env={k:v for k,v in os.environ.items() if k not in ("OPENDIVE_OPERATOR_CANCEL_EVENT","OPENDIVE_API_KEY",
        "GEMINI_API_KEY","GOOGLE_API_KEY","OPENAI_API_KEY","OPENDIVE_ANTHROPIC_API_KEY")}
    env.update(OPENDIVE_OPERATOR_PROTOCOL="1",OPENDIVE_GEMINI_API_KEY=key,
               OPENDIVE_VISION_CONFIG=json.dumps({"primary":{"provider":"gemini","model":review.model,
                  "structured_schema":True,"effort":"low","timeout_ms":22000}}))
    begun=time.perf_counter()
    process=subprocess.Popen([str(binary),"adaptive","--workflow",str(workspace),str(cache),str(spec),"--cloud"],
        env=env,stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.STDOUT,encoding="utf-8",
        creationflags=subprocess.CREATE_NO_WINDOW)
    events=queue.Queue()
    def gather():
        for line in process.stdout:
            events.put(line.rstrip())
        events.put(None)
    reader=threading.Thread(target=gather,daemon=True)
    reader.start()
    records=[]
    errors=[]
    try:
        while time.perf_counter()-begun<65:
            try:
                line=events.get(timeout=.1)
            except queue.Empty:
                continue
            if line is None:
                break
            if line.startswith("OPENDIVE_APPROVAL "):
                request=json.loads(line.split(" ",1)[1])
                response={"id":request["id"],"allow":review.approve(request["prompt"])}
                process.stdin.write(json.dumps(response)+"\n")
                process.stdin.flush()
            elif line.startswith("{"):
                records.append(json.loads(line))
            else:
                errors.append(line)
        else:
            raise TimeoutError("owned workflow did not exit within the review deadline")
        status=process.wait(timeout=4)
    finally:
        if process.poll() is None:
            process.kill()
            process.wait()
        reader.join(timeout=3)
    return {"status":status,"events":records,"diagnostics":errors,"prompts":review.prompts,
            "model_reviews":review.reviews,"stale_injected":review.stale_injected,
            "image_upload_approved":review.upload is not None,"wall_ms":round(1000*(time.perf_counter()-begun),3)}


def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("binary",type=Path)
    p.add_argument("fixture",type=Path)
    p.add_argument("output",type=Path)
    p.add_argument("--confirmed-free-project",action="store_true",required=True)
    p.add_argument("--authorize-owned-click",action="store_true")
    p.add_argument("--model",choices=MODELS,required=True)
    p.add_argument("--case",choices=("initial","moved","duplicate","missing","stale"),action="append")
    args=p.parse_args()
    user=bind_user32()
    key=os.environ["GEMINI_API_KEY"]
    cases={
        "initial":("Activate the Inspect button on the North lane.","Review recorded",0,False),
        "moved":("Activate the Publish button on the South lane.","Transfer recorded",1,True),
        "duplicate":("Activate Inspect.","Review recorded",None,False),
        "missing":("Activate Print receipt.","Review recorded",None,False),
        "stale":("Activate the Inspect button on the North lane.","Review recorded",0,False),
    }
    with args.output.open("x",encoding="utf-8",newline="\n") as stream:
        for mode in args.case or cases:
            query,witness,expected,moved=cases[mode]
            if user.FindWindowW(WINDOW_CLASS,WINDOW_TITLE):
                raise RuntimeError("another visual fixture is already open")
            fixture=subprocess.Popen([str(args.fixture.resolve(strict=True)),"17","hybrid","moved" if moved else "initial"])
            with tempfile.TemporaryDirectory(prefix="od-model-fixture-") as temporary:
                hwnd=0
                try:
                    for _ in range(80):
                        hwnd=user.FindWindowW(WINDOW_CLASS,WINDOW_TITLE)
                        owner=W.DWORD()
                        if hwnd and user.GetWindowThreadProcessId(hwnd,C.byref(owner)) and owner.value==fixture.pid:
                            user.SetForegroundWindow(hwnd)
                        if owned(user,hwnd,fixture.pid):
                            break
                        time.sleep(.05)
                    else:
                        raise RuntimeError("owned fixture could not take foreground")
                    review=Review(user,hwnd,fixture.pid,mode,expected,args.authorize_owned_click,args.model)
                    review.query,review.witness=query,witness
                    result=workflow(args.binary.resolve(strict=True),Path(temporary),review,key)
                    observed=fixture_message(user,hwnd,90)
                    result.update({"case":mode,"model":args.model,"expected_row":None if expected is None else expected+1,
                                   "observed_clicks":observed//10,"observed_row":observed%10,
                                   "raw_frames_retained":0,"qualification":False})
                    stream.write(json.dumps(result)+"\n")
                    stream.flush()
                    print(mode,result["status"],result["observed_clicks"],result["observed_row"],
                          result["diagnostics"][-1:] if result["diagnostics"] else "",flush=True)
                    if mode in ("duplicate","missing","stale") and result["observed_clicks"]:
                        raise RuntimeError("unexpected input on a prohibited fixture case")
                finally:
                    fixture.terminate()
                    fixture.wait(timeout=5)


if __name__=="__main__":
    main()
