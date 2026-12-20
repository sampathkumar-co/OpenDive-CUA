"""Verify native-first, frame-bound candidate review on an owned foreground window."""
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

from g4_supervised_fixture import WINDOW_CLASS, WINDOW_TITLE, bind_user32, fixture_message, owned


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary",type=Path)
    parser.add_argument("fixture",type=Path)
    parser.add_argument("output",type=Path)
    parser.add_argument("--query",default="Inspect")
    parser.add_argument("--expect-query-matches",type=int)
    parser.add_argument("--expect-shortlist-status")
    parser.add_argument("--expect-control-row",type=int,choices=(0,1))
    parser.add_argument("--layout",choices=("initial","moved"),default="initial")
    parser.add_argument("--batch-count",type=int,choices=range(1,9),default=1)
    args=parser.parse_args()
    user=bind_user32()
    if user.FindWindowW(WINDOW_CLASS,WINDOW_TITLE):
        raise RuntimeError("another visual fixture is open")
    fixture=subprocess.Popen([str(args.fixture.resolve(strict=True)),"17","hybrid",args.layout])
    try:
        for _ in range(80):
            hwnd=user.FindWindowW(WINDOW_CLASS,WINDOW_TITLE)
            pid=W.DWORD()
            if hwnd and user.GetWindowThreadProcessId(hwnd,C.byref(pid)) and pid.value==fixture.pid:
                user.SetForegroundWindow(hwnd)
                if owned(user,hwnd,fixture.pid):
                    break
            time.sleep(.05)
        else:
            raise RuntimeError("owned fixture could not take foreground")
        with tempfile.TemporaryDirectory(prefix="od-inventory-") as folder:
            request=Path(folder)/"review.json"
            request.write_text(json.dumps({"window":{"pid":fixture.pid,"class":WINDOW_CLASS,"name":WINDOW_TITLE},
                "query":args.query,"visual_fallback":True,"inventory_review":True}),encoding="utf-8")
            env={k:v for k,v in os.environ.items() if not k.endswith("_API_KEY")}
            env.update(OPENDIVE_OPERATOR_PROTOCOL="1",OPENDIVE_BLOCK_VISUAL_UPLOAD="1")
            command="--visual-locate" if args.batch_count==1 else "--visual-locate-batch"
            process=subprocess.Popen([str(args.binary.resolve(strict=True)),"adaptive",command,*([str(request)]*args.batch_count)],
                stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.STDOUT,encoding="utf-8",
                env=env,creationflags=subprocess.CREATE_NO_WINDOW)
            events=queue.Queue()
            def read():
                for line in process.stdout:
                    events.put(line.rstrip())
                events.put(None)
            thread=threading.Thread(target=read,daemon=True)
            thread.start()
            approvals=[]
            results=[]
            details=[]
            deadline=time.perf_counter()+35
            try:
                while time.perf_counter()<deadline:
                    try:
                        line=events.get(timeout=.1)
                    except queue.Empty:
                        continue
                    if line is None:
                        break
                    if line.startswith("OPENDIVE_APPROVAL "):
                        message=json.loads(line.split(" ",1)[1])
                        name,_,data=message["prompt"].partition("? ")
                        allowed_ops={"Inspect desktop for selected window":None,
                            "Inspect exact selected window controls":"desktop_uia_observe",
                            "Capture selected window for local candidate inventory":"desktop_visual_model_image"}
                        value=json.loads(data)
                        scope=value.get("request",value).get("window",value.get("window",value))
                        allow=(name in allowed_ops and (allowed_ops[name] is None or value.get("type")==allowed_ops[name])
                               and scope.get("pid")==fixture.pid and scope.get("class")==WINDOW_CLASS
                               and scope.get("name")==WINDOW_TITLE and scope.get("handle",hwnd)==hwnd
                               and owned(user,hwnd,fixture.pid))
                        approvals.append({"name":name,"allowed":allow})
                        process.stdin.write(json.dumps({"id":message["id"],"allow":allow})+"\n")
                        process.stdin.flush()
                    elif line.startswith("{"):
                        results.append(json.loads(line))
                    else:
                        details.append(line)
                else:
                    raise TimeoutError("local inventory did not return before the review deadline")
                status=process.wait(timeout=3)
            finally:
                if process.poll() is None:
                    process.kill()
                    process.wait()
                thread.join(timeout=3)
        clicks=fixture_message(user,hwnd,90)
        expected_box=None
        if args.expect_control_row is not None:
            assert owned(user,hwnd,fixture.pid)
            expected_box=[fixture_message(user,hwnd,91,args.expect_control_row,axis) for axis in range(4)]
        with args.output.open("x",encoding="utf-8",newline="\n") as output:
            json.dump({"exit":status,"approvals":approvals,"events":results,"diagnostics":details,"observed_clicks":clicks,"expected_box":expected_box},output,indent=2)
            output.write("\n")
        assert status==0 and clicks==0,details
        reviews=[r for r in results if r.get("route")=="visual_inventory"]
        assert len(reviews)==args.batch_count,details
        assert len(approvals)==3*args.batch_count and all(prompt["allowed"] for prompt in approvals)
        for event in reviews:
            assert event["perception"]["image_sha256_base64"]==event["image_sha256_base64"]
            assert event["perception"]["window"]["pid"]==fixture.pid and event["model_calls"]==0
            assert event["authority"]=="review_only" and event["input_dispatched"] is False
            assert event["executable_target"] is False and event["task_completed"] is False
            if args.expect_query_matches is not None:
                assert event["query_match_count"]==args.expect_query_matches,event
                assert event["shape_scope_complete"] is (args.expect_query_matches!=1),event
            if args.expect_shortlist_status is not None:
                assert event["shortlist_status"]==args.expect_shortlist_status,event["shortlist_status"]
            if expected_box is not None:
                entry,=event["shortlist"]
                assert entry["evidence"]=="enclosing_surface"
                region=entry["region"]
                source=event["perception"]["source"]
                x=source["x"]+region["x"]
                y=source["y"]+region["y"]
                left,top,right,bottom=expected_box
                width=max(0,min(right,x+region["width"])-max(left,x))
                height=max(0,min(bottom,y+region["height"])-max(top,y))
                shared=width*height
                total=(right-left)*(bottom-top)+region["width"]*region["height"]-shared
                assert shared*5>=total*4,(region,expected_box)
            print(json.dumps({"shortlist_status":event.get("shortlist_status"),"query_match_count":event.get("query_match_count"),
                "shape_region":event.get("shape_region"),"candidates":len(event["candidates"]),"ocr_status":event["ocr_status"],
                "capture_us":event["capture_us"],"perception_us":event["timings_us"]["total"],
                "elapsed_us":event["elapsed_us"],"outside_input":clicks,"model_calls":event["model_calls"]}))
    finally:
        fixture.terminate()
        fixture.wait(timeout=5)


if __name__=="__main__":
    main()
